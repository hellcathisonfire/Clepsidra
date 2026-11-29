//! UI for Nascente (search) and Afluente (browser, copied links, toasts).

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString};

use crate::afluente::{InboxView, WebKind, WebPhase, fmt_duration};
use crate::config::Config;
use crate::fmt;
use crate::i18n::{t, tf};
use crate::manager::Manager;
use crate::model::{Toast, ToastKind, UiEvent};
use crate::nascente::{Results, Severity, Version, WaitMode};
use crate::ui::{UiState, model, notice, show_main, ss, sync};
use crate::{
    App, AppWindow, BrowserRow, Chip, FormatOpt, InboxRow, InsideFile, Reason, RecentRow, ResultRow, SourceRow, SourceRun, Theme, ToastWindow,
    WaitRow,
};

const HEIGHTS: [u32; 5] = [0, 2160, 1440, 1080, 720];
const CONTAINERS: [&str; 3] = ["mp4", "mkv", "webm"];
const AUDIO: [&str; 4] = ["mp3", "m4a", "opus", "flac"];

struct ToastSlot {
    id: u64,
    win: ToastWindow,
    item: Option<u64>,
    kind: ToastKind,
    /// Current y offset from the bottom (logical px), for restacking.
    slot: usize,
}

#[derive(Default)]
pub(crate) struct MoreState {
    expanded: HashSet<usize>,
    results_query: String,
    toasts: Vec<ToastSlot>,
    queue: VecDeque<Toast>,
    palette_timer: Option<slint::Timer>,
    inbox_uids: Vec<u64>,
    sel_uid: Option<u64>,
}

// ------------------------------------------------------------------ helpers

fn eta_text(s: Option<u64>) -> String {
    match s {
        None => "—".into(),
        Some(s) if s < 60 => t("< 1 min"),
        Some(s) if s < 3600 => tf("~{} min", &[&(s / 60).max(1)]),
        Some(s) if s < 86400 => tf("~{} h {} min", &[&(s / 3600), &(s / 60 % 60)]),
        Some(_) => t("days"),
    }
}

fn ago(ts: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let now = if crate::demo::enabled() { 1_795_840_000 } else { now };
    let d = (now - ts).max(0);
    if d < 60 {
        t("just now")
    } else if d < 3600 {
        tf("{} min ago", &[&(d / 60)])
    } else if d < 86400 {
        tf("{} h ago", &[&(d / 3600)])
    } else {
        fmt::date(ts)
    }
}

fn seen_text(v: &Version) -> String {
    match v.sites.len() {
        0 => String::new(),
        1 => v.sites[0].clone(),
        2 => format!("{}, {}", v.sites[0], v.sites[1]),
        n => tf("{} + {} more", &[&v.sites[0], &(n - 1)]),
    }
}

fn version_note(v: &Version) -> String {
    v.reasons
        .iter()
        .find(|r| r.sev == Severity::Bad)
        .or_else(|| v.reasons.iter().find(|r| r.sev == Severity::Warn))
        .map(|r| r.text.clone())
        .unwrap_or_default()
}

fn version_row(v: &Version, work: usize) -> ResultRow {
    ResultRow {
        is_work: false,
        key: ss(&v.key),
        work: work as i32,
        expanded: false,
        title: ss(""),
        year: ss(""),
        meta: ss(""),
        summary: ss(""),
        quality: ss(v.quality()),
        tags: model(v.tags().into_iter().map(SharedString::from).collect()),
        best: v.best,
        note: ss(version_note(v)),
        size: ss(if v.size > 0 { fmt::bytes(v.size) } else { "—".into() }),
        seen: ss(seen_text(v)),
        seen_n: v.sites.len() as i32,
        seeds: ss(v.seeds.map(|s| s.to_string()).unwrap_or_else(|| if v.web_seeded { "web".into() } else { "—".into() })),
        trust: v.trust as i32,
        instant: v.instant,
        time: ss(eta_text(v.eta_secs())),
    }
}

fn media_word(m: Option<&str>) -> String {
    match m {
        Some("video") => t("Film or video"),
        Some("audio") => t("Audio"),
        Some("software") => t("Software"),
        _ => t("Release"),
    }
}

fn chips(r: &Results) -> Vec<Chip> {
    let p = &r.understood;
    let mut c = Vec::new();
    let mut add = |k: &str, v: String| c.push(Chip { k: ss(t(k).to_uppercase()), v: ss(v) });
    if !p.title.is_empty() {
        add("Title", p.title.clone());
    }
    if let Some(y) = p.year {
        add("Year", y.to_string());
    }
    if let Some(s) = p.season {
        add("Season", s.to_string());
    }
    if let Some(e) = p.episode {
        add("Episode", e.to_string());
    }
    if let Some(r) = p.resolution {
        add("Quality", if r == 2160 { "4K".into() } else { format!("{r}p") });
    }
    if let Some(a) = p.audio {
        add("Audio", if a == "multi" { t("Dual audio") } else { lang_name(a) });
    }
    if let Some(sb) = p.subs {
        add("Subtitles", lang_name(sb));
    }
    if let Some(cd) = p.codec {
        add("Codec", cd.into());
    }
    if p.hdr {
        add("HDR", t("Yes"));
    }
    c
}

fn lang_name(code: &str) -> String {
    match code {
        "pt" => "Português".into(),
        "es" => "Español".into(),
        "en" => "English".into(),
        o => o.to_uppercase(),
    }
}

// ----------------------------------------------------------------- results

fn render_results(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();
    app.set_searching(m.nascente.searching.load(std::sync::atomic::Ordering::Relaxed));
    let Some(r) = m.last_results() else { return };
    {
        let mut s = st.borrow_mut();
        if s.more.results_query != r.query {
            s.more.results_query = r.query.clone();
            s.more.expanded = (0..r.works.len().min(1)).collect();
        }
    }
    app.set_understood(model(chips(&r)));
    app.set_runs(model(
        r.runs
            .iter()
            .map(|x| SourceRun {
                name: ss(&x.name),
                info: ss(match &x.found {
                    Ok(n) => format!("{n} · {:.1} s", x.ms as f64 / 1000.0),
                    Err(e) => e.chars().take(60).collect(),
                }),
                ok: x.found.is_ok(),
            })
            .collect(),
    ));
    let nv: usize = r.works.iter().map(|w| w.versions.len()).sum();
    app.set_r_summary(ss(tf("{} releases → {} versions → {} works", &[&r.releases, &nv, &r.works.len()])));
    app.set_r_footer(ss(tf("Searched {} sources in {} s · from this PC only", &[&r.runs.len(), &format!("{:.1}", r.elapsed_ms as f64 / 1000.0)])));
    let expanded = st.borrow().more.expanded.clone();
    let mut rows = Vec::new();
    for (i, w) in r.works.iter().enumerate() {
        let best = w.versions.iter().find(|v| v.best).or(w.versions.first());
        let open = expanded.contains(&i);
        rows.push(ResultRow {
            is_work: true,
            key: ss(format!("work:{i}")),
            work: i as i32,
            expanded: open,
            title: ss(&w.title),
            year: ss(w.year.map(|y| y.to_string()).unwrap_or_default()),
            meta: ss(match best {
                Some(b) => format!("{} · {} {}", media_word(w.media), t("best:"), b.quality()),
                None => media_word(w.media),
            }),
            summary: ss(tf("{} versions", &[&w.versions.len()])),
            quality: ss(""),
            tags: model(vec![]),
            best: false,
            note: ss(""),
            size: ss(""),
            seen: ss(""),
            seen_n: 0,
            seeds: ss(""),
            trust: 0,
            instant: false,
            time: ss(""),
        });
        if open {
            rows.extend(w.versions.iter().map(|v| version_row(v, i)));
        }
    }
    app.set_has_results(!r.works.is_empty());
    app.set_results(model(rows));

    // palette: the best version of each work
    let pal: Vec<ResultRow> = r
        .works
        .iter()
        .enumerate()
        .take(5)
        .filter_map(|(i, w)| {
            let v = w.versions.iter().find(|v| v.best).or(w.versions.first())?;
            let mut row = version_row(v, i);
            row.title = ss(match w.year {
                Some(y) => format!("{} ({y})", w.title),
                None => w.title.clone(),
            });
            row.meta = ss(format!("{} · {} · {}", row.size, seen_text(v), tf("{} seeds", &[&row.seeds])));
            Some(row)
        })
        .collect();
    let n = pal.len() as i32;
    app.set_palette_rows(model(pal));
    if app.get_palette_sel() >= n {
        app.set_palette_sel(0);
    }
}

fn render_inside(win: &AppWindow, m: &Arc<Manager>) {
    let app = win.global::<App>();
    let ins = m.inside();
    app.set_inside_key(ss(&ins.key));
    app.set_inside_loading(ins.loading);
    app.set_inside_error(ss(ins.error.clone().unwrap_or_default()));
    let Some(v) = ins.version.clone() else { return };
    app.set_inside_title(ss(&v.raw_title));
    let src = tf("{} source(s): {}", &[&v.sites.len(), &v.sites.join(", ")]);
    app.set_inside_meta(ss(if ins.files.is_empty() {
        format!("{} · {}", if v.size > 0 { fmt::bytes(v.size) } else { "—".into() }, src)
    } else if ins.peers > 0 {
        format!("{} · {} · {}", fmt::bytes(v.size), src, tf("file list from {} peers", &[&ins.peers]))
    } else {
        format!("{} · {} · {}", fmt::bytes(v.size), src, t("file list from the .torrent"))
    }));
    app.set_inside_trust(v.trust as i32);
    app.set_inside_verdict(ss(if v.trust >= 70 {
        t("Looks genuine")
    } else if v.trust >= 45 {
        t("Probably fine. Check the files below")
    } else {
        t("Suspicious: probably fake or harmful")
    }));
    app.set_inside_reasons(model(
        v.reasons
            .iter()
            .map(|r| Reason {
                sev: ss(match r.sev {
                    Severity::Good => "good",
                    Severity::Warn => "warn",
                    Severity::Bad => "bad",
                }),
                text: ss(&r.text),
            })
            .collect(),
    ));
    app.set_inside_files(model(
        ins.files
            .iter()
            .take(400)
            .map(|(p, sz)| {
                let l = p.to_lowercase();
                let risky = crate::nascente::is_risky_file(p);
                let tag = if risky {
                    t("PROGRAM")
                } else if [".rar", ".zip", ".7z"].iter().any(|e| l.ends_with(e)) {
                    t("ARCHIVE")
                } else if [".srt", ".ass", ".vtt", ".sub"].iter().any(|e| l.ends_with(e)) {
                    t("SUBTITLES")
                } else {
                    String::new()
                };
                InsideFile { name: ss(p), tag: ss(tag), size: ss(fmt::bytes(*sz)), risky }
            })
            .collect(),
    ));
    // The most trusted version of the same work, to offer instead.
    let best = m
        .last_results()
        .and_then(|r| r.works.iter().find(|w| w.versions.iter().any(|x| x.key == v.key)).and_then(|w| w.versions.iter().find(|x| x.best).map(|x| x.key.clone())))
        .unwrap_or_default();
    app.set_inside_best(ss(if v.trust < 45 { best } else { String::new() }));
}

// ------------------------------------------------------------------ inbox

fn format_of(i: &InboxView, streams: u32) -> (String, String) {
    match (i.kind, &i.choice) {
        (WebKind::Media, Some(c)) if c.audio_only => (tf("Audio · {}", &[&c.audio_format.to_uppercase()]), t("best quality")),
        (WebKind::Media, Some(c)) => {
            let h = i.media.as_ref().and_then(|m| m.heights.iter().find(|h| c.max_height == 0 || h.0 <= c.max_height).map(|h| h.0));
            (
                match h {
                    Some(h) => tf("Video · {}", &[&if h >= 2160 { "4K".to_string() } else { format!("{h}p") }]),
                    None => t("Video"),
                },
                c.container.to_uppercase(),
            )
        }
        _ => (t("File"), tf("{} connections", &[&streams])),
    }
}

fn render_inbox(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();
    let items = m.inbox();
    let rows: Vec<InboxRow> = items
        .iter()
        .map(|i| {
            let (f, note) = format_of(i, m.config().web_streams);
            InboxRow {
                uid: i.uid as i32,
                thumb: ss(&i.thumb),
                dur: ss(i.duration.map(fmt_duration).unwrap_or_default()),
                title: ss(&i.title),
                site: ss(&i.site),
                from: ss(&i.from),
                format: ss(if i.phase == WebPhase::Checking { t("Checking…") } else { f }),
                format_note: ss(if i.phase == WebPhase::Checking { String::new() } else { note }),
                size: ss(i.size.map(fmt::bytes).unwrap_or_else(|| "—".into())),
                phase: ss(match i.phase {
                    WebPhase::Checking => "checking",
                    WebPhase::Failed => "failed",
                    _ => "ready",
                }),
                error: ss(i.error.clone().unwrap_or_default()),
                media: i.kind == WebKind::Media,
            }
        })
        .collect();
    let uids: Vec<u64> = items.iter().map(|i| i.uid).collect();
    let sel_uid = st.borrow().more.sel_uid;
    let sel = sel_uid.and_then(|u| uids.iter().position(|x| *x == u)).map(|p| p as i32).unwrap_or(if uids.is_empty() { -1 } else { 0 });
    {
        let mut s = st.borrow_mut();
        s.more.inbox_uids = uids.clone();
        s.more.sel_uid = (sel >= 0).then(|| uids[sel as usize]);
    }
    sync(app.get_inbox(), rows, |mm| app.set_inbox(mm));
    app.set_inbox_sel(sel);
    if sel >= 0 {
        let i = &items[sel as usize];
        app.set_o_title(ss(&i.title));
        let mut sub = vec![i.site.clone()];
        if let Some(u) = i.media.as_ref().and_then(|m| m.uploader.clone()) {
            sub.push(u);
        }
        sub.push(i.from.clone());
        app.set_o_sub(ss(sub.join(" · ")));
        app.set_o_dur(ss(i.duration.map(fmt_duration).unwrap_or_default()));
        app.set_o_thumb(ss(match i.kind {
            WebKind::Media => t("VIDEO PREVIEW"),
            WebKind::File => i.thumb.clone(),
        }));
        app.set_o_media(i.kind == WebKind::Media && i.media.is_some());
        let c = i.choice.clone();
        app.set_o_audio(c.as_ref().is_some_and(|c| c.audio_only));
        let heights = i.media.as_ref().map(|m| m.heights.clone()).unwrap_or_default();
        let sel_h = c
            .as_ref()
            .and_then(|c| heights.iter().find(|h| c.max_height == 0 || h.0 <= c.max_height).map(|h| h.0))
            .unwrap_or(0);
        app.set_o_height(sel_h as i32);
        app.set_o_formats(model(
            heights
                .iter()
                .map(|(h, sz)| FormatOpt {
                    label: ss(match *h {
                        2160 => "4K · 2160p".to_string(),
                        h => format!("{h}p"),
                    }),
                    size: ss(sz.map(fmt::bytes).unwrap_or_default()),
                    height: *h as i32,
                })
                .collect(),
        ));
        let subs = i.media.as_ref().map(|m| m.subtitles.clone()).unwrap_or_default();
        app.set_o_subs(ss(if subs.is_empty() {
            String::new()
        } else {
            tf("Subtitles available: {}", &[&subs.iter().take(8).map(|s| lang_name(s)).collect::<Vec<_>>().join(", ")])
        }));
        app.set_o_dir(ss(&i.dir));
        app.set_o_size(ss(i.size.map(fmt::bytes).unwrap_or_default()));
        app.set_o_phase(ss(match i.phase {
            WebPhase::Checking => "checking",
            WebPhase::Failed => "failed",
            _ => "ready",
        }));
        app.set_o_error(ss(i.error.clone().unwrap_or_default()));
    }
    let recent: Vec<RecentRow> = m
        .browser_recent()
        .into_iter()
        .map(|(uid, name, from, p, speed)| RecentRow {
            key: ss(format!("w:{uid}")),
            name: ss(name),
            from: ss(from),
            pct: ss(format!("{:.0}%", p * 100.0)),
            progress: p,
            speed: ss(if speed > 0 { fmt::speed(speed) } else if p >= 1.0 { t("done") } else { String::new() }),
        })
        .collect();
    sync(app.get_recent(), recent, |mm| app.set_recent(mm));
}

// ------------------------------------------------------------------ toasts

fn place_toast(w: &ToastWindow, slot: usize, slide: f32) {
    use slint::winit_030::WinitWindowAccessor;
    w.window().with_winit_window(|ww| {
        if let Some(mon) = ww.current_monitor().or_else(|| ww.primary_monitor()) {
            let sf = ww.scale_factor();
            let size = mon.size();
            let pos = mon.position();
            let width = (400.0 * sf) as i32;
            let height = (164.0 * sf) as i32;
            let margin = (16.0 * sf) as i32;
            let gap = (10.0 * sf) as i32;
            let taskbar = (48.0 * sf) as i32;
            let x = pos.x + size.width as i32 - width - margin + (slide as f64 * 48.0 * sf) as i32;
            let bottom = pos.y + size.height as i32 - taskbar - margin;
            let y = bottom - height - slot as i32 * (height + gap);
            ww.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(x, y));
        }
    });
}

/// Slide a toast in from the right with an ease-out curve.
fn slide_in(w: &ToastWindow, slot: usize) {
    let weak = w.as_weak();
    let step = Rc::new(RefCell::new(0u32));
    let timer = Rc::new(slint::Timer::default());
    let t2 = timer.clone();
    place_toast(w, slot, 1.0);
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(15), move || {
        let mut s = step.borrow_mut();
        *s += 1;
        let p = (*s as f32 / 16.0).min(1.0);
        let eased = 1.0 - (1.0 - p).powi(4);
        if let Some(w) = weak.upgrade() {
            place_toast(&w, slot, 1.0 - eased);
        }
        if p >= 1.0 {
            t2.stop();
        }
    });
    std::mem::forget(timer);
}

fn show_toast(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>, toast: Toast) {
    if st.borrow().more.toasts.len() >= 3 {
        st.borrow_mut().more.queue.push_back(toast);
        return;
    }
    let Ok(w) = ToastWindow::new() else { return };
    w.set_dark(win.global::<Theme>().get_dark());
    w.set_accent(ss(toast.kind.accent()));
    w.set_thumb(ss(&toast.thumb));
    w.set_cap(ss(&toast.cap));
    w.set_ttl(ss(&toast.title));
    w.set_body(ss(&toast.body));
    w.set_primary(ss(&toast.primary));
    w.set_secondary(ss(toast.secondary.clone().unwrap_or_default()));
    w.set_has_bar(toast.kind == ToastKind::Browser);
    w.set_sticky(toast.kind == ToastKind::Checking);
    let id = toast.id;
    {
        let m2 = m.clone();
        let ww = win.as_weak();
        let st2 = st.clone();
        w.on_act(move |primary| {
            m2.toast_action(id, primary);
            if let Some(win) = ww.upgrade() {
                close_toast(&win, &m2, &st2, id, false);
            }
        });
    }
    {
        let m2 = m.clone();
        let ww = win.as_weak();
        let st2 = st.clone();
        w.on_dismiss(move || {
            m2.dismiss_toast(id);
            if let Some(win) = ww.upgrade() {
                close_toast(&win, &m2, &st2, id, false);
            }
        });
    }
    let slot = st.borrow().more.toasts.len();
    place_toast(&w, slot, 1.0);
    let _ = w.show();
    slide_in(&w, slot);
    st.borrow_mut().more.toasts.push(ToastSlot { id, win: w, item: toast.item, kind: toast.kind, slot });
}

fn close_toast(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>, id: u64, _from_backend: bool) {
    let removed = {
        let mut s = st.borrow_mut();
        let pos = s.more.toasts.iter().position(|t| t.id == id);
        pos.map(|p| s.more.toasts.remove(p))
    };
    if let Some(t) = removed {
        let _ = t.win.hide();
        // Move the others down into the gap.
        let mut s = st.borrow_mut();
        for (i, other) in s.more.toasts.iter_mut().enumerate() {
            if other.slot != i {
                other.slot = i;
                place_toast(&other.win, i, 0.0);
            }
        }
    }
    let next = st.borrow_mut().more.queue.pop_front();
    if let Some(n) = next {
        let (w, m, st) = (win.as_weak(), m.clone(), st.clone());
        slint::Timer::single_shot(Duration::from_millis(250), move || {
            if let Some(win) = w.upgrade() {
                show_toast(&win, &m, &st, n);
            }
        });
    }
}

fn update_toasts(m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    for t in st.borrow().more.toasts.iter() {
        if t.kind == ToastKind::Browser {
            if let Some((p, speed)) = t.item.and_then(|u| m.web_progress(u)) {
                t.win.set_bar(p);
                t.win.set_bar_text(ss(if speed > 0 { fmt::speed(speed) } else { format!("{:.0}%", p * 100.0) }));
            }
        }
    }
}

// --------------------------------------------------------------- events

pub(crate) fn handle_event(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>, ev: UiEvent) {
    match ev {
        UiEvent::Toast(t) => show_toast(win, m, st, t),
        UiEvent::CloseToast(id) => close_toast(win, m, st, id, true),
        UiEvent::ShowInbox(uid) => {
            st.borrow_mut().more.sel_uid = Some(uid);
            win.global::<App>().set_view(ss("inbox"));
            render_inbox(win, m, st);
            show_main(win);
        }
        UiEvent::SearchDone => render_results(win, m, st),
        UiEvent::LookInside(_) => render_inside(win, m),
        _ => {}
    }
}

/// Every second, from the main refresh.
pub(crate) fn refresh(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();
    let cfg = m.config();
    app.set_n_inbox(m.inbox_count() as i32);
    app.set_n_browser(m.browser_count() as i32);
    app.set_n_media(m.media_count() as i32);
    let waits = m.wait_lists();
    app.set_n_waiting(waits.len() as i32);
    app.set_n_sources(m.nascente.sources.read().iter().filter(|s| s.enabled).count() as i32);
    app.set_clip_on(cfg.clipboard_watch);
    app.set_browser_name(ss(m.web.browser_connected().unwrap_or_default()));
    app.set_searching(m.nascente.searching.load(std::sync::atomic::Ordering::Relaxed));

    let view = app.get_view();
    if view == "inbox" {
        render_inbox(win, m, st);
    }
    if view == "waiting" || view == "sources" {
        let rows: Vec<WaitRow> = waits
            .iter()
            .map(|w| WaitRow {
                id: w.id as i32,
                query: ss(&w.query),
                mode: match w.mode {
                    WaitMode::Ask => 0,
                    WaitMode::Auto => 1,
                    WaitMode::AutoInstant => 2,
                },
                every: ss(tf("every {} h", &[&w.every_hours])),
                last: ss(if w.last_run == 0 { t("not checked yet") } else { tf("checked {}", &[&ago(w.last_run)]) }),
                fresh: w.fresh as i32,
                error: ss(w.last_error.clone().unwrap_or_default()),
            })
            .collect();
        sync(app.get_waits(), rows, |mm| app.set_waits(mm));
        let last = m.last_results();
        let rows: Vec<SourceRow> = m
            .nascente
            .sources
            .read()
            .iter()
            .map(|s| {
                let run = last.as_ref().and_then(|r| r.runs.iter().find(|x| x.id == s.id).cloned());
                let (status, ok) = match (&s.kind, run) {
                    (_, Some(r)) => match r.found {
                        Ok(n) => (tf("{} results last time", &[&n]), true),
                        Err(e) => (e.chars().take(200).collect(), false),
                    },
                    _ => (String::new(), true),
                };
                SourceRow {
                    id: ss(&s.id),
                    name: ss(&s.name),
                    info: ss(s.describe()),
                    enabled: s.enabled,
                    builtin: s.builtin(),
                    status: ss(status),
                    ok,
                }
            })
            .collect();
        sync(app.get_sources(), rows, |mm| app.set_sources(mm));
    }
    if app.get_s_tab() == 2 && view == "settings" {
        app.set_s_browsers(model(browser_rows(m)));
        app.set_s_ytdlp(ss(ytdlp_text(m)));
    }
    update_toasts(m, st);
}

fn ytdlp_text(m: &Arc<Manager>) -> String {
    match m.ytdlp_status() {
        Some(v) => tf("version {} · YouTube, X, Reddit, Instagram, TikTok and 1,000+ more", &[&v]),
        None => t("Downloaded the first time you grab a video · YouTube, X, Reddit and 1,000+ more"),
    }
}

fn browser_rows(m: &Arc<Manager>) -> Vec<BrowserRow> {
    let connected = m.web.browser_connected();
    crate::platform::browsers()
        .into_iter()
        .map(|(name, page, _)| {
            let on = (!m.config().bridge_clients.is_empty() && connected.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&name)))
                || (crate::demo::enabled() && name == "Helium");
            BrowserRow {
                status: ss(if on { t("Connected · taking over downloads") } else { t("Found · extension not added") }),
                action: ss(if on { t("Reinstall") } else { t("Add extension") }),
                name: ss(name),
                page: ss(page),
            }
        })
        .collect()
}

// ------------------------------------------------------------- settings

pub(crate) fn load_settings(win: &AppWindow, c: &Config, m: &Arc<Manager>) {
    let app = win.global::<App>();
    app.set_s_bt_on(c.browser_takeover);
    app.set_s_bt_min(ss(format!("{}", c.browser_min_mb)));
    app.set_s_bt_wait(c.browser_wait);
    app.set_s_bt_excluded(ss(c.browser_excluded.join(", ")));
    app.set_s_clip_on(c.clipboard_watch);
    app.set_s_notify_found(c.notify_found);
    app.set_s_notify_failed(c.notify_failed);
    app.set_s_media_dir(ss(c.media_dir.display().to_string()));
    app.set_s_media_height(HEIGHTS.iter().position(|h| *h == c.media_max_height).unwrap_or(3) as i32);
    app.set_s_media_container(CONTAINERS.iter().position(|x| *x == c.media_container).unwrap_or(0) as i32);
    app.set_s_media_audio(AUDIO.iter().position(|x| *x == c.media_audio_format).unwrap_or(0) as i32);
    app.set_s_media_subs(ss(&c.media_subs));
    app.set_s_cobalt_url(ss(&c.cobalt_url));
    app.set_s_cobalt_key(ss(crate::secrets::load_cobalt_key().unwrap_or_default()));
    app.set_s_web_streams(ss(c.web_streams.to_string()));
    app.set_s_every(ss(c.nascente_every_hours.to_string()));
    app.set_s_browsers(model(browser_rows(m)));
    app.set_s_ytdlp(ss(ytdlp_text(m)));
}

pub(crate) fn save_settings(app: &App, c: &mut Config) -> Result<(), String> {
    let bad = |what: &str| tf("Check “{}”: it should be a number.", &[&t(what)]);
    c.browser_takeover = app.get_s_bt_on();
    c.browser_min_mb = app.get_s_bt_min().trim().replace(',', ".").parse::<f64>().map_err(|_| bad("Only files bigger than"))?.max(0.0);
    c.browser_wait = app.get_s_bt_wait();
    c.browser_excluded = app
        .get_s_bt_excluded()
        .split([',', ' ', ';'])
        .map(|s| s.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    c.clipboard_watch = app.get_s_clip_on();
    c.notify_found = app.get_s_notify_found();
    c.notify_failed = app.get_s_notify_failed();
    let md = app.get_s_media_dir().trim().to_string();
    if !md.is_empty() {
        c.media_dir = PathBuf::from(md);
    }
    c.media_max_height = HEIGHTS.get(app.get_s_media_height() as usize).copied().unwrap_or(1080);
    c.media_container = CONTAINERS.get(app.get_s_media_container() as usize).unwrap_or(&"mp4").to_string();
    c.media_audio_format = AUDIO.get(app.get_s_media_audio() as usize).unwrap_or(&"mp3").to_string();
    c.media_subs = app.get_s_media_subs().replace(' ', "");
    c.cobalt_url = app.get_s_cobalt_url().trim().to_string();
    c.web_streams = app.get_s_web_streams().trim().parse::<u32>().map_err(|_| bad("Connections per file"))?.clamp(1, 64);
    c.nascente_every_hours = app.get_s_every().trim().parse::<u32>().map_err(|_| bad("Check every"))?.clamp(1, 168);
    if let Err(e) = crate::secrets::store_cobalt_key(&app.get_s_cobalt_key()) {
        tracing::warn!("cobalt key: {e:#}");
    }
    Ok(())
}

// ------------------------------------------------------------------ wiring

macro_rules! weak {
    ($win:expr, $m:expr, $st:expr, |$w:ident, $mm:ident, $s:ident $(, $arg:ident)*| $body:block) => {{
        let ww = $win.as_weak();
        let $mm = $m.clone();
        let $s = $st.clone();
        move |$($arg),*| {
            let Some($w) = ww.upgrade() else { return };
            let _ = (&$s, &$w);
            $body
        }
    }};
}

pub(crate) fn wire(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();

    app.on_run_search(weak!(win, m, st, |w, m, st, q| {
        let q = q.trim().to_string();
        if q.is_empty() {
            return;
        }
        let app = w.global::<App>();
        app.set_q(ss(&q));
        app.set_view(ss("search"));
        st.borrow_mut().more.results_query.clear();
        m.search(q);
    }));
    app.on_toggle_work(weak!(win, m, st, |w, m, st, i| {
        {
            let mut s = st.borrow_mut();
            let i = i as usize;
            if !s.more.expanded.remove(&i) {
                s.more.expanded.insert(i);
            }
        }
        render_results(&w, &m, &st);
    }));
    app.on_look_inside(weak!(win, m, st, |w, m, st, key| {
        w.global::<App>().set_inside_open(true);
        m.look_inside(key.to_string());
        render_inside(&w, &m);
    }));
    app.on_download_result(weak!(win, m, st, |w, m, st, key| {
        let _ = &w;
        m.search_download(key.to_string());
    }));
    app.on_save_wait(weak!(win, m, st, |w, m, st, q| {
        let _ = &w;
        if !q.trim().is_empty() {
            m.add_wait_list(q.to_string());
        }
    }));
    app.on_palette_edited(weak!(win, m, st, |w, m, st, text| {
        let _ = &w;
        let text = text.trim().to_string();
        let timer = slint::Timer::default();
        if text.chars().count() >= 2 {
            let m2 = m.clone();
            timer.start(slint::TimerMode::SingleShot, Duration::from_millis(420), move || m2.search(text.clone()));
        }
        st.borrow_mut().more.palette_timer = Some(timer);
    }));
    app.on_palette_go(weak!(win, m, st, |w, m, st, key| {
        let app = w.global::<App>();
        let q = app.get_palette_q().trim().to_string();
        app.set_palette_open(false);
        if q.is_empty() {
            app.set_view(ss("search"));
            return;
        }
        app.set_q(ss(&q));
        app.set_view(ss("search"));
        let same = m.last_results().is_some_and(|r| r.query == q);
        if !same {
            st.borrow_mut().more.results_query.clear();
            m.search(q);
        } else if let Some(r) = m.last_results() {
            if let Some(i) = r.works.iter().position(|w| w.versions.iter().any(|v| v.key == key.as_str())) {
                st.borrow_mut().more.expanded.insert(i);
            }
            render_results(&w, &m, &st);
        }
    }));
    app.on_palette_download_best(weak!(win, m, st, |w, m, st| {
        let app = w.global::<App>();
        let rows = app.get_palette_rows();
        let sel = app.get_palette_sel().max(0) as usize;
        if let Some(r) = rows.row_data(sel).or_else(|| rows.row_data(0)) {
            app.set_palette_open(false);
            m.search_download(r.key.to_string());
        }
    }));
    app.on_wait_mode(weak!(win, m, st, |w, m, st, id, mode| {
        let _ = &w;
        m.set_wait_mode(id as u64, match mode {
            1 => WaitMode::Auto,
            2 => WaitMode::AutoInstant,
            _ => WaitMode::Ask,
        });
        refresh(&w, &m, &st);
    }));
    app.on_wait_remove(weak!(win, m, st, |w, m, st, id| {
        m.remove_wait_list(id as u64);
        refresh(&w, &m, &st);
    }));
    app.on_wait_run(weak!(win, m, st, |w, m, st, id| {
        m.run_wait_list_now(id as u64);
        notice(&w, t("Checking now…"));
    }));
    app.on_wait_open(weak!(win, m, st, |w, m, st, q| {
        let app = w.global::<App>();
        if let Some(l) = m.wait_lists().iter().find(|l| l.query == q.as_str()) {
            m.wait_seen(l.id);
        }
        app.set_q(q.clone());
        app.set_view(ss("search"));
        st.borrow_mut().more.results_query.clear();
        m.search(q.to_string());
    }));
    app.on_source_toggle(weak!(win, m, st, |w, m, st, id, on| {
        m.nascente.toggle_source(&id, on);
        refresh(&w, &m, &st);
    }));
    app.on_source_remove(weak!(win, m, st, |w, m, st, id| {
        m.nascente.remove_source(&id);
        refresh(&w, &m, &st);
    }));
    app.on_source_add(weak!(win, m, st, |w, m, st| {
        let app = w.global::<App>();
        let url = app.get_tz_url().trim().to_string();
        let stremio = app.get_tz_kind() == 1;
        let check = if stremio { crate::nascente::sources::stremio_base(&url) } else { url.clone() };
        if url::Url::parse(&check).is_err() {
            notice(&w, t("That address isn't valid."));
            return;
        }
        if stremio {
            m.nascente.add_stremio(app.get_tz_name().to_string(), url);
        } else {
            m.nascente.add_torznab(app.get_tz_name().to_string(), url, app.get_tz_key().trim().to_string());
        }
        app.set_tz_name(ss(""));
        app.set_tz_url(ss(""));
        app.set_tz_key(ss(""));
        refresh(&w, &m, &st);
        notice(&w, t("Source added. It's used from the next search."));
    }));

    // ---- Afluente
    app.on_paste_link(weak!(win, m, st, |w, m, st| {
        crate::ui::begin_from_clipboard(&w, &m);
    }));
    app.on_inbox_select(weak!(win, m, st, |w, m, st, i| {
        let uid = st.borrow().more.inbox_uids.get(i as usize).copied();
        st.borrow_mut().more.sel_uid = uid;
        render_inbox(&w, &m, &st);
    }));
    app.on_inbox_start(weak!(win, m, st, |w, m, st, uid| {
        let uid = uid as u64;
        match m.inbox().iter().find(|i| i.uid == uid).map(|i| i.phase) {
            Some(WebPhase::Failed) => m.web_retry(uid),
            _ => m.web_start(uid),
        }
        render_inbox(&w, &m, &st);
    }));
    app.on_inbox_remove(weak!(win, m, st, |w, m, st, uid| {
        m.web_remove(uid as u64, false);
        render_inbox(&w, &m, &st);
    }));
    app.on_inbox_audio(weak!(win, m, st, |w, m, st, audio| {
        if let Some(uid) = st.borrow().more.sel_uid {
            m.web_set_choice(uid, |c| c.audio_only = audio);
        }
        render_inbox(&w, &m, &st);
    }));
    app.on_inbox_height(weak!(win, m, st, |w, m, st, h| {
        if let Some(uid) = st.borrow().more.sel_uid {
            m.web_set_choice(uid, |c| c.max_height = h as u32);
        }
        render_inbox(&w, &m, &st);
    }));
    app.on_inbox_browse(weak!(win, m, st, |w, m, st| {
        let Some(uid) = st.borrow().more.sel_uid else { return };
        let task = rfd::AsyncFileDialog::new().pick_folder();
        let m2 = m.clone();
        m.rt.spawn(async move {
            if let Some(f) = task.await {
                m2.web_set_dir(uid, f.path().to_path_buf());
            }
        });
    }));
    app.on_inbox_start_all(weak!(win, m, st, |w, m, st| {
        m.web_start_all();
        render_inbox(&w, &m, &st);
    }));
    app.on_inbox_clear(weak!(win, m, st, |w, m, st| {
        m.web_clear_inbox();
        render_inbox(&w, &m, &st);
    }));

    // ---- settings extras
    app.on_s_browse_media(weak!(win, m, st, |w, m, st| {
        let task = rfd::AsyncFileDialog::new().pick_folder();
        let ww = w.as_weak();
        m.rt.spawn(async move {
            if let Some(f) = task.await {
                let p = f.path().display().to_string();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(w) = ww.upgrade() {
                        w.global::<App>().set_s_media_dir(ss(p));
                    }
                });
            }
        });
    }));
    app.on_s_forget_browsers(weak!(win, m, st, |w, m, st| {
        m.forget_browsers();
        notice(&w, t("Browsers disconnected. Each one will ask again before sending downloads."));
    }));
    app.on_s_update_ytdlp(weak!(win, m, st, |w, m, st| {
        m.refresh_tools(true);
        w.global::<App>().set_s_ytdlp(ss(t("Updating…")));
    }));
    app.on_s_add_extension(weak!(win, m, st, |w, m, st, name| {
        match crate::afluente::extension::install(&m.paths.tools_dir, &name) {
            Ok(dir) => {
                let page = crate::platform::browsers().into_iter().find(|b| b.0 == name.as_str());
                crate::platform::reveal(&dir.join("manifest.json"));
                if let Some((_, page, exe)) = page {
                    if let Ok(mut c) = arboard::Clipboard::new() {
                        let _ = c.set_text(page.clone());
                    }
                    if !exe.is_empty() {
                        let _ = std::process::Command::new(&exe).arg(&page).spawn();
                    }
                    notice(&w, tf("Extension saved. In {}, open {} (copied), turn on Developer mode, then Load unpacked and pick the selected folder.", &[&name, &page]));
                } else {
                    notice(&w, tf("Extension saved to {}", &[&dir.display()]));
                }
            }
            Err(e) => notice(&w, tf("Couldn't save the extension: {}", &[&e])),
        }
    }));

    let _: ModelRc<ResultRow> = app.get_results();
    demo_setup(win, m);
}

/// Preview mode helpers for screenshots: CLEPSIDRA_DEMO_VIEW=search|inside|palette|inbox|waiting|sources|afluente|toasts
fn demo_setup(win: &AppWindow, m: &Arc<Manager>) {
    if !crate::demo::enabled() {
        return;
    }
    let Ok(view) = std::env::var("CLEPSIDRA_DEMO_VIEW") else { return };
    let app = win.global::<App>();
    let q = std::env::var("CLEPSIDRA_DEMO_Q").unwrap_or_else(|_| "night of the living dead 1968 1080p".into());
    match view.as_str() {
        "search" | "inside" => {
            app.set_q(ss(&q));
            app.set_view(ss("search"));
            m.search(q);
            if view == "inside" {
                let (w, m2) = (win.as_weak(), m.clone());
                slint::Timer::single_shot(Duration::from_millis(1500), move || {
                    if let (Some(w), Some(r)) = (w.upgrade(), m2.last_results()) {
                        if let Some(v) = r.works.first().and_then(|wk| wk.versions.iter().find(|v| v.trust < 45).or(wk.versions.last())) {
                            w.global::<App>().invoke_look_inside(ss(&v.key));
                        }
                    }
                });
            }
        }
        "palette" => {
            app.set_palette_q(ss(&q));
            app.set_palette_open(true);
            m.search(q);
        }
        "afluente" => {
            app.set_view(ss("settings"));
            app.set_s_tab(2);
        }
        "toasts" => {
            let m2 = m.clone();
            slint::Timer::single_shot(Duration::from_millis(800), move || {
                let mk = |id: u64, kind: ToastKind, item: Option<u64>, cap: &str, title: &str, body: &str, thumb: &str, primary: &str, secondary: Option<&str>| Toast {
                    id,
                    kind,
                    item,
                    cap: cap.to_string(),
                    title: title.into(),
                    body: body.to_string(),
                    thumb: thumb.into(),
                    primary: t(primary),
                    secondary: secondary.map(t),
                };
                m2.emit(UiEvent::Toast(mk(9101, ToastKind::Failed, None, &tf("Couldn't read this link · {}", &[&"reddit.com"]), "r/blender: “My first animation, 3 months in”", &tf("{} Kept in Ready to start in case you want to retry.", &[&t("The post was removed or is private.")]), "FAILED", "Retry", Some("Dismiss"))));
                m2.emit(UiEvent::Toast(mk(9102, ToastKind::Browser, Some(9005), &tf("Taken over from {}", &[&"Helium"]), "debian-13.3.0-amd64-netinst.iso", &tf("Downloading with {} connections instead of 1.", &[&16]), ".ISO", "Show", Some("Give back to the browser"))));
                m2.emit(UiEvent::Toast(mk(9103, ToastKind::Video, Some(9001), &tf("Video found · {}", &[&"youtube.com"]), "Spring: Blender Open Movie", &format!("7:44 · {} · {}", tf("up to {}", &[&"4K"]), t("waiting in Ready to start. Nothing downloads until you press Start.")), "VIDEO", "Choose format", Some("Undo"))));
            });
        }
        "credits" => app.set_show_credits(true),
        v => app.set_view(ss(v)),
    }
}
