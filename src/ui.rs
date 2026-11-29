//! Connects the Slint windows to the manager.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::config::Config;
use crate::engine::Source;
use crate::fmt;
use crate::i18n::{t, tf};
use crate::manager::{Manager, sanitize_name};
use crate::model::*;
use crate::{AddRow, App, AppWindow, FileRow, NavItem, PeerRow, Place, ReadyPrompt, Segment, Stat, Theme, TorrentRow, TrackerRow, Tray};

const VIDEO: [&str; 10] = ["mkv", "mp4", "avi", "mov", "m4v", "webm", "ts", "wmv", "mpg", "mpeg"];
const ARCHIVE_EXT: [&str; 3] = [".zip", ".rar", ".7z"];

pub(crate) fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

pub(crate) fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// Replace a model's rows in place when the length is unchanged (keeps scroll
/// position and avoids flicker); otherwise swap in a new model.
pub(crate) fn sync<T: Clone + PartialEq + 'static>(cur: ModelRc<T>, new: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    if cur.row_count() == new.len() {
        for (i, v) in new.into_iter().enumerate() {
            if cur.row_data(i).as_ref() != Some(&v) {
                cur.set_row_data(i, v);
            }
        }
    } else {
        set(model(new));
    }
}

fn ext(path: &str) -> String {
    path.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
}

fn is_archive(path: &str) -> bool {
    let l = path.to_ascii_lowercase();
    ARCHIVE_EXT.iter().any(|e| l.ends_with(e)) || l.ends_with(".7z.001")
}

// ---------------------------------------------------------------- add state

struct Node {
    name: String,
    depth: i32,
    dir: bool,
    /// For files: index into preview.files. For folders: the path prefix.
    file: Option<usize>,
    prefix: String,
}

struct AddState {
    preview: Preview,
    nodes: Vec<Node>,
    wanted: Vec<bool>,
    /// File path -> new file name.
    file_renames: HashMap<String, String>,
    /// Folder prefix -> new folder name.
    dir_renames: HashMap<String, String>,
    tb_touched: bool,
    name_touched_from: String,
}

impl AddState {
    fn new(p: Preview) -> Self {
        let mut s = Self {
            wanted: vec![true; p.files.len()],
            nodes: vec![],
            file_renames: HashMap::new(),
            dir_renames: HashMap::new(),
            tb_touched: false,
            name_touched_from: p.name.clone(),
            preview: p,
        };
        s.rebuild();
        s
    }

    /// Merge a newer preview for the same token, keeping the user's choices.
    fn update(&mut self, p: Preview) {
        let files_changed = p.files.len() != self.preview.files.len()
            || p.files.iter().zip(&self.preview.files).any(|(a, b)| a.path != b.path || a.index != b.index);
        if files_changed {
            let old: HashMap<String, bool> =
                self.preview.files.iter().zip(&self.wanted).map(|(f, w)| (f.path.clone(), *w)).collect();
            self.wanted = p.files.iter().map(|f| old.get(&f.path).copied().unwrap_or(true)).collect();
        }
        self.preview = p;
        if files_changed {
            self.rebuild();
        }
    }

    fn multi(&self) -> bool {
        self.preview.files.len() > 1
    }

    fn rebuild(&mut self) {
        let mut nodes = Vec::new();
        let mut order: Vec<usize> = (0..self.preview.files.len()).collect();
        order.sort_by(|a, b| {
            let (pa, pb) = (&self.preview.files[*a].path, &self.preview.files[*b].path);
            // folders first within each level, then by name
            let (da, db) = (pa.matches('/').count(), pb.matches('/').count());
            pa.rsplit_once('/').map(|x| x.0).cmp(&pb.rsplit_once('/').map(|x| x.0)).then(db.cmp(&da)).then(pa.cmp(pb))
        });
        let base = if self.multi() {
            nodes.push(Node { name: self.preview.name.clone(), depth: 0, dir: true, file: None, prefix: String::new() });
            1
        } else {
            0
        };
        let mut seen_dirs: std::collections::HashSet<String> = Default::default();
        for i in order {
            let path = &self.preview.files[i].path;
            let parts: Vec<&str> = path.split('/').collect();
            for d in 0..parts.len().saturating_sub(1) {
                let prefix = parts[..=d].join("/");
                if seen_dirs.insert(prefix.clone()) {
                    nodes.push(Node {
                        name: parts[d].to_string(),
                        depth: base + d as i32,
                        dir: true,
                        file: None,
                        prefix,
                    });
                }
            }
            nodes.push(Node {
                name: parts.last().unwrap_or(&"").to_string(),
                depth: base + parts.len() as i32 - 1,
                dir: false,
                file: Some(i),
                prefix: path.clone(),
            });
        }
        self.nodes = nodes;
    }

    fn files_under(&self, prefix: &str) -> Vec<usize> {
        self.preview
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| prefix.is_empty() || f.path == prefix || f.path.starts_with(&format!("{prefix}/")))
            .map(|(i, _)| i)
            .collect()
    }

    fn final_path(&self, i: usize) -> String {
        let path = &self.preview.files[i].path;
        let parts: Vec<&str> = path.split('/').collect();
        let mut out = Vec::new();
        for d in 0..parts.len() {
            let prefix = parts[..=d].join("/");
            let renamed = if d + 1 == parts.len() { self.file_renames.get(path) } else { self.dir_renames.get(&prefix) };
            out.push(renamed.cloned().unwrap_or_else(|| parts[d].to_string()));
        }
        out.join("/")
    }

    fn rows(&self) -> Vec<AddRow> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(id, n)| {
                let (wanted, partial, size, renamed, name) = if let Some(i) = n.file {
                    let f = &self.preview.files[i];
                    let rn = self.file_renames.get(&f.path);
                    (self.wanted[i], false, f.size, rn.is_some(), rn.cloned().unwrap_or_else(|| n.name.clone()))
                } else {
                    let idx = self.files_under(&n.prefix);
                    let on = idx.iter().filter(|&&i| self.wanted[i]).count();
                    let size: u64 = idx.iter().map(|&i| self.preview.files[i].size).sum();
                    let rn = self.dir_renames.get(&n.prefix);
                    let name = if n.depth == 0 && self.multi() { String::new() } else { rn.cloned().unwrap_or_else(|| n.name.clone()) };
                    (on == idx.len() && !idx.is_empty(), on > 0 && on < idx.len(), size, rn.is_some(), name)
                };
                AddRow {
                    id: id as i32,
                    name: ss(name),
                    depth: n.depth,
                    dir: n.dir,
                    size: ss(fmt::bytes(size)),
                    wanted,
                    partial,
                    archive: n.file.is_some_and(|i| is_archive(&self.preview.files[i].path)),
                    renamed,
                }
            })
            .collect()
    }
}

// ------------------------------------------------------------------- ui state

#[derive(Clone)]
struct PromptReq {
    uid: u64,
    name: String,
    size: u64,
    dest: String,
    countdown: u32,
}

#[derive(Default)]
pub(crate) struct UiState {
    pub(crate) more: crate::ui_more::MoreState,
    add: Option<AddState>,
    prompts: VecDeque<PromptReq>,
    prompt: Option<(u64, ReadyPrompt)>,
    rows: Vec<String>,
    snap: Option<Arc<Snapshot>>,
}

pub struct Ui {
    _win: AppWindow,
    _tray: Tray,
}

impl Ui {
    pub fn new(m: Arc<Manager>, start_hidden: bool) -> anyhow::Result<Self> {
        let win = AppWindow::new()?;
        let tray = Tray::new()?;
        let st = Rc::new(RefCell::new(UiState::default()));
        let cfg = m.config();

        win.global::<Theme>().set_dark(cfg.theme != "light");
        let lang = crate::i18n::apply(&cfg.language);
        win.global::<App>().set_language(ss(lang.code()));
        let app = win.global::<App>();
        app.set_version(ss(format!("{} {} · {}", t("version"), env!("CARGO_PKG_VERSION"), crate::CODENAME)));
        load_settings(&win, &cfg, &m);

        // ---- events from the backend
        {
            let w = win.as_weak();
            m.set_notifier(move |ev| {
                let w = w.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(win) = w.upgrade() {
                        HANDLER.with(|h| {
                            if let Some(f) = h.borrow().as_ref() {
                                f(&win, ev);
                            }
                        });
                    }
                });
            });
        }
        {
            let m2 = m.clone();
            let st2 = st.clone();
            HANDLER.with(|h| {
                *h.borrow_mut() = Some(Box::new(move |win: &AppWindow, ev: UiEvent| handle_event(win, &m2, &st2, ev)));
            });
        }

        wire_main(&win, &m, &st);
        wire_add(&win, &m, &st);
        wire_settings(&win, &m);
        wire_window(&win, &m);
        wire_tray(&tray, &win, &m);
        crate::ui_more::wire(&win, &m, &st);

        // ---- refresh loop
        {
            let w = win.as_weak();
            let tw = tray.as_weak();
            let m2 = m.clone();
            let st2 = st.clone();
            let timer = slint::Timer::default();
            timer.start(slint::TimerMode::Repeated, Duration::from_millis(1000), move || {
                if let Some(win) = w.upgrade() {
                    refresh(&win, &m2, &st2);
                    if let Some(tray) = tw.upgrade() {
                        let s = m2.snapshot();
                        let cfg = m2.config();
                        tray.set_alt(s.alt);
                        tray.set_tip(ss(if cfg.tray_speed {
                            format!("Clepsidra · ↓ {} · ↑ {}", fmt::speed(s.down), fmt::speed(s.up))
                        } else {
                            "Clepsidra".into()
                        }));
                    }
                }
            });
            std::mem::forget(timer);
        }
        refresh(&win, &m, &st);

        if !start_hidden {
            win.show()?;
        }
        Ok(Self { _win: win, _tray: tray })
    }
}

thread_local! {
    static PENDING: RefCell<VecDeque<Source>> = RefCell::new(VecDeque::new());
    static HANDLER: RefCell<Option<Box<dyn Fn(&AppWindow, UiEvent)>>> = RefCell::new(None);
}

pub(crate) fn show_main(win: &AppWindow) {
    let _ = win.show();
    win.window().set_minimized(false);
    use slint::winit_030::WinitWindowAccessor;
    win.window().with_winit_window(|w| w.focus_window());
}

pub(crate) fn notice(win: &AppWindow, msg: String) {
    win.global::<App>().set_notice(ss(&msg));
    let w = win.as_weak();
    slint::Timer::single_shot(Duration::from_secs(7), move || {
        if let Some(win) = w.upgrade() {
            if win.global::<App>().get_notice() == msg.as_str() {
                win.global::<App>().set_notice(ss(""));
            }
        }
    });
}

fn handle_event(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>, ev: UiEvent) {
    match ev {
        UiEvent::Preview(p) => {
            {
                let mut s = st.borrow_mut();
                match &mut s.add {
                    Some(a) if a.preview.token == p.token => a.update(p),
                    Some(a) => {
                        // A newer add replaces an unconfirmed one.
                        m.cancel_add(a.preview.token);
                        s.add = Some(AddState::new(p));
                        let cfg = m.config();
                        init_add_defaults(win, &cfg);
                    }
                    None => {
                        s.add = Some(AddState::new(p));
                        let cfg = m.config();
                        init_add_defaults(win, &cfg);
                    }
                }
            }
            render_add(win, m, st);
            win.global::<App>().set_add_open(true);
        }
        UiEvent::PromptReady { uid, name, size, dest, countdown } => {
            st.borrow_mut().prompts.push_back(PromptReq { uid, name, size, dest, countdown });
            next_prompt(win, m, st);
        }
        UiEvent::ShowWindow => show_main(win),
        UiEvent::Notice(msg) => notice(win, msg),
        other => crate::ui_more::handle_event(win, m, st, other),
    }
}

fn next_prompt(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    if st.borrow().prompt.is_some() {
        return;
    }
    let Some(req) = st.borrow_mut().prompts.pop_front() else { return };
    let Ok(p) = ReadyPrompt::new() else {
        m.start_job(req.uid);
        return;
    };
    p.set_dark(win.global::<Theme>().get_dark());
    p.set_name(ss(&req.name));
    p.set_detail(ss(format!("{} → {}", fmt::bytes(req.size), req.dest)));
    p.set_total(req.countdown.max(1) as i32);
    p.set_left(req.countdown.max(1) as i32);
    p.set_mode(ss("count"));
    {
        let m2 = m.clone();
        let uid = req.uid;
        p.on_start_now(move || m2.start_job(uid));
    }
    {
        let m2 = m.clone();
        let uid = req.uid;
        p.on_later(move || m2.hold_job(uid));
    }
    {
        let w = win.as_weak();
        let m2 = m.clone();
        let st2 = st.clone();
        p.on_dismiss(move || {
            if let Some((_, p)) = st2.borrow_mut().prompt.take() {
                let _ = p.hide();
            }
            if let Some(win) = w.upgrade() {
                let st3 = st2.clone();
                let m3 = m2.clone();
                slint::Timer::single_shot(Duration::from_millis(300), move || next_prompt(&win, &m3, &st3));
            }
        });
    }
    let _ = p.show();
    use slint::winit_030::WinitWindowAccessor;
    p.window().with_winit_window(|w| {
        if let Some(mon) = w.current_monitor() {
            let scale = mon.scale_factor();
            let size = mon.size();
            let pos = mon.position();
            let x = pos.x + size.width as i32 - ((440.0 + 20.0) * scale) as i32;
            let y = pos.y + size.height as i32 - ((220.0 + 64.0) * scale) as i32;
            w.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(x, y));
        }
    });
    st.borrow_mut().prompt = Some((req.uid, p));
}

// ------------------------------------------------------------------ refresh

fn place_of(i: &ItemView) -> String {
    let p = PathBuf::from(&i.save_dir);
    let last = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if last == sanitize_name(&i.name) || last == i.name {
        p.parent().map(|x| x.display().to_string()).unwrap_or(i.save_dir.clone())
    } else {
        i.save_dir.clone()
    }
}

fn matches_nav(i: &ItemView, nav: &str) -> bool {
    match nav {
        "dl" => i.kind == Kind::Downloading,
        "tb" => i.torbox && i.kind != Kind::Done,
        "seed" => i.kind == Kind::Seeding,
        "done" => matches!(i.kind, Kind::Done | Kind::Extracting),
        "paused" => i.kind == Kind::Paused,
        "err" => i.kind == Kind::Error,
        "browser" => i.info_hash == "web:browser",
        "media" => i.info_hash == "web:media",
        _ => true,
    }
}

fn spark_path(v: &[f32]) -> (String, bool) {
    let max = v.iter().copied().fold(0.0f32, f32::max);
    if v.is_empty() || max <= 0.0 {
        return ("M0 16.5 L84 16.5".into(), false);
    }
    let n = 22usize;
    let offset = n.saturating_sub(v.len());
    let mut d = String::new();
    for (k, val) in v.iter().enumerate() {
        let x = (offset + k) as f32 * 4.0;
        let y = 16.5 - val / max * 15.0;
        d.push_str(&format!("{}{x:.1} {y:.1}", if k == 0 { "M" } else { "L" }));
    }
    (d, true)
}

fn graph_paths(down: &[f32], up: &[f32]) -> (String, String, String, String) {
    let max = down.iter().chain(up.iter()).copied().fold(0.0f32, f32::max);
    // round the scale up to a tidy number of MB/s
    let nice = {
        let mbs = (max / 1_000_000.0).max(0.1);
        let steps = [0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0, 1024.0];
        steps.iter().copied().find(|s| *s >= mbs).unwrap_or(mbs) * 1_000_000.0
    };
    let path = |v: &[f32]| -> String {
        if v.is_empty() {
            return "M0 195 L440 195".into();
        }
        let n = 300usize;
        let off = n.saturating_sub(v.len());
        let mut d = String::new();
        for (k, val) in v.iter().enumerate() {
            let x = (off + k) as f32 * 440.0 / (n as f32 - 1.0);
            let y = 195.0 - (val / nice).min(1.0) * 185.0;
            d.push_str(&format!("{}{x:.1} {y:.1}", if k == 0 { "M" } else { "L" }));
        }
        d
    };
    let dp = path(down);
    let start_x = if down.is_empty() { 0.0 } else { (300usize.saturating_sub(down.len())) as f32 * 440.0 / 299.0 };
    let area = format!("{dp} L440 196 L{start_x:.1} 196 Z");
    (dp, path(up), area, format!("{}", fmt::speed(nice as u64)))
}

fn refresh(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();
    let snap = m.snapshot();
    let nav = app.get_nav_filter().to_string();
    let place = app.get_place_filter().to_string();
    let q = app.get_search().to_lowercase();

    let visible: Vec<&ItemView> = snap
        .items
        .iter()
        .filter(|i| matches_nav(i, &nav))
        .filter(|i| place.is_empty() || place_of(i) == place)
        .filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q) || i.save_dir.to_lowercase().contains(&q))
        .collect();

    let rows: Vec<TorrentRow> = visible
        .iter()
        .map(|i| {
            let (spark, live) = spark_path(&i.spark);
            TorrentRow {
                key: ss(&i.key),
                name: ss(&i.name),
                size: ss(if i.size > 0 { fmt::bytes(i.size) } else { "—".into() }),
                progress: i.progress,
                pct: ss(i.progress_label.clone().unwrap_or_else(|| {
                    if i.progress >= 0.9995 { "100%".into() } else { format!("{:.1}%", i.progress * 100.0) }
                })),
                status: ss(&i.status),
                kind: ss(i.kind.code()),
                down: ss(fmt::speed_or_dash(i.down)),
                up: ss(if i.torbox { "—".into() } else { fmt::speed_or_dash(i.up) }),
                eta: ss(if i.kind == Kind::Seeding { "∞".into() } else { fmt::eta(i.eta) }),
                sp: ss(match (i.seeds, i.peers) {
                    (Some(s), Some(p)) => format!("{s} / {}", p.saturating_sub(s)),
                    _ => "—".into(),
                }),
                ratio: ss(i.ratio.map(|r| format!("{r:.2}")).unwrap_or_else(|| "—".into())),
                torbox: i.torbox,
                extract: i.extract,
                spark: ss(spark),
                spark_live: live,
            }
        })
        .collect();

    // Update in place when the list didn't change shape, so scrolling stays put.
    let keys: Vec<String> = rows.iter().map(|r| r.key.to_string()).collect();
    let current = app.get_rows();
    let same = st.borrow().rows == keys && current.row_count() == rows.len();
    if same {
        for (i, r) in rows.into_iter().enumerate() {
            if current.row_data(i).as_ref() != Some(&r) {
                current.set_row_data(i, r);
            }
        }
    } else {
        app.set_rows(model(rows));
        st.borrow_mut().rows = keys;
    }

    // nav counts
    let count = |id: &str| snap.items.iter().filter(|i| matches_nav(i, id)).count() as i32;
    let nav_items = [
        ("all", "All", "all"),
        ("dl", "Downloading", "dl"),
        ("tb", "Torbox", "wait"),
        ("seed", "Seeding", "seed"),
        ("done", "Completed", "done"),
        ("paused", "Paused", "paused"),
        ("err", "Errored", "err"),
    ]
    .iter()
    .map(|(id, label, kind)| NavItem { id: ss(id), label: ss(t(label)), count: count(id), kind: ss(kind) })
    .collect::<Vec<_>>();
    let cur_nav = app.get_nav();
    if cur_nav.row_count() != nav_items.len() {
        app.set_nav(model(nav_items));
    } else {
        for (i, n) in nav_items.into_iter().enumerate() {
            if cur_nav.row_data(i).as_ref() != Some(&n) {
                cur_nav.set_row_data(i, n);
            }
        }
    }

    let mut places: HashMap<String, i32> = HashMap::new();
    for i in &snap.items {
        *places.entry(place_of(i)).or_default() += 1;
    }
    let mut places: Vec<(String, i32)> = places.into_iter().collect();
    places.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    places.truncate(3);
    let places: Vec<Place> = places.into_iter().map(|(p, c)| Place { path: ss(p), count: c }).collect();
    if app.get_places().iter().collect::<Vec<_>>() != places {
        app.set_places(model(places));
    }

    let total: u64 = snap.items.iter().map(|i| i.size).sum();
    app.set_summary(ss(if snap.items.len() == 1 {
        tf("1 torrent · {}", &[&fmt::bytes(total)])
    } else {
        tf("{} torrents · {}", &[&snap.items.len(), &fmt::bytes(total)])
    }));

    // status bar
    app.set_st_connected(snap.port.is_some());
    app.set_st_conn(ss(match (snap.port, &snap.engine_error) {
        (Some(p), _) => tf("Connected · port {}", &[&p]),
        (None, Some(_)) => t("Peer-to-peer unavailable · see log"),
        (None, None) => t("Not listening for peers"),
    }));
    app.set_st_dht(ss(tf("DHT {} nodes", &[&snap.dht_nodes])));
    let cfg = m.config();
    let drive = cfg.download_dir.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    app.set_st_free(ss(match snap.free_space {
        Some(f) => tf("Free on {} {}", &[&drive, &fmt::bytes(f)]),
        None => String::new(),
    }));
    app.set_st_torbox_on(snap.torbox.configured);
    app.set_st_torbox_ok(snap.torbox.connected);
    app.set_st_torbox(ss(if snap.torbox.connected {
        tf("Torbox · {} active", &[&snap.torbox.active])
    } else if snap.torbox.error.is_some() {
        t("Torbox · offline")
    } else {
        t("Torbox · connecting")
    }));
    app.set_alt_on(snap.alt);
    app.set_st_down(ss(format!("{} [{}]", fmt::speed(snap.down), snap.limit_text.0)));
    app.set_st_up(ss(format!("{} [{}]", fmt::speed(snap.up), snap.limit_text.1)));

    st.borrow_mut().snap = Some(snap.clone());
    refresh_details(win, m, false);
    crate::ui_more::refresh(win, m, st);
}

fn refresh_details(win: &AppWindow, m: &Arc<Manager>, fresh: bool) {
    let app = win.global::<App>();
    let key = app.get_selected().to_string();
    if key.is_empty() {
        app.set_d_name(ss(""));
        return;
    }
    let snap = m.snapshot();
    let Some(item) = snap.items.iter().find(|i| i.key == key) else {
        app.set_selected(ss(""));
        app.set_d_name(ss(""));
        return;
    };
    let d = m.details(&key);
    app.set_d_name(ss(&item.name));
    app.set_d_kind(ss(item.kind.code()));
    app.set_d_pct(ss(format!("{:.1}%", item.progress * 100.0)));
    app.set_d_is_torbox(item.torbox);
    app.set_d_can_edit(d.can_edit_files);
    let stats: Vec<Stat> = d.stats.iter().map(|(k, v)| Stat { k: ss(k), v: ss(v) }).collect();
    sync(app.get_d_stats(), stats, |m| app.set_d_stats(m));
    let segs: Vec<Segment> = d.segments.iter().take(400).map(|(w, f)| Segment { weight: *w, fill: *f }).collect();
    sync(app.get_d_segments(), segs, |m| app.set_d_segments(m));
    let files: Vec<FileRow> = d
        .files
        .iter()
        .map(|f| FileRow {
            index: f.index as i32,
            path: ss(&f.path),
            size: ss(if f.size > 0 { fmt::bytes(f.size) } else { String::new() }),
            progress: f.progress,
            wanted: f.wanted,
        })
        .collect();
    if fresh {
        app.set_d_files(model(files));
    } else {
        sync(app.get_d_files(), files, |m| app.set_d_files(m));
    }
    let peers: Vec<PeerRow> = d
        .peers
        .iter()
        .map(|p| PeerRow {
            addr: ss(&p.addr),
            client: ss(&p.client),
            kind: ss(&p.kind),
            fetched: ss(fmt::bytes(p.fetched)),
            uploaded: ss(fmt::bytes(p.uploaded)),
        })
        .collect();
    sync(app.get_d_peers(), peers, |m| app.set_d_peers(m));
    let trackers: Vec<TrackerRow> = d.trackers.iter().map(|(u, s)| TrackerRow { url: ss(u), status: ss(s) }).collect();
    sync(app.get_d_trackers(), trackers, |m| app.set_d_trackers(m));
    let (gd, gu, area, max) = graph_paths(&d.hist_down, &d.hist_up);
    app.set_d_graph_down(ss(gd));
    app.set_d_graph_up(ss(gu));
    app.set_d_graph_area(ss(area));
    app.set_d_graph_max(ss(max));
    app.set_d_cur_down(ss(fmt::speed(item.down)));
    app.set_d_cur_up(ss(fmt::speed(item.up)));
    if fresh {
        app.set_d_lim_down(ss(fmt::mbs_text(d.limit_down.map(|b| b as f64 / 1e6).unwrap_or(0.0))));
        app.set_d_lim_up(ss(fmt::mbs_text(d.limit_up.map(|b| b as f64 / 1e6).unwrap_or(0.0))));
    }
}

// --------------------------------------------------------------- wiring

pub(crate) fn begin_from_clipboard(win: &AppWindow, m: &Arc<Manager>) {
    let clip = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
    let clip = clip.trim().to_string();
    if clip.starts_with("magnet:") {
        m.begin_add(Source::Magnet(clip));
    } else if let Some(url) = crate::afluente::classify::single_link(&clip) {
        use crate::afluente::classify::{LinkKind, classify};
        let kind = classify(&url);
        m.paste_link(url);
        if !matches!(kind, Some(LinkKind::Magnet | LinkKind::TorrentFile)) {
            win.global::<App>().set_view(ss("inbox"));
        }
    } else {
        let app = win.global::<App>();
        app.set_magnet_text(ss(""));
        app.set_show_magnet(true);
    }
}

fn wire_main(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_select(move |key| {
        if let Some(win) = w.upgrade() {
            let app = win.global::<App>();
            let changed = app.get_selected() != key;
            app.set_selected(key);
            refresh_details(&win, &m2, changed);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_filter_changed(move || {
        if let Some(win) = w.upgrade() {
            refresh(&win, &m2, &st2);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_add_file(move || {
        let w = w.clone();
        let m3 = m2.clone();
        let task = rfd::AsyncFileDialog::new().add_filter(t("Torrent files"), &["torrent"]).set_title(t("Add torrent")).pick_files();
        m2.rt.spawn(async move {
            let Some(files) = task.await else { return };
            let mut sources = Vec::new();
            for f in files {
                let name = f.file_name();
                let bytes = f.read().await;
                sources.push(Source::File { name, bytes: bytes.into() });
            }
            let _ = slint::invoke_from_event_loop(move || {
                if w.upgrade().is_none() {
                    return;
                }
                let mut it = sources.into_iter();
                if let Some(first) = it.next() {
                    PENDING.with(|p| p.borrow_mut().extend(it));
                    m3.begin_add(first);
                }
            });
        });
    });

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_paste_magnet(move || {
        if let Some(win) = w.upgrade() {
            begin_from_clipboard(&win, &m2);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_submit_magnet(move |text| {
        let t = text.trim().to_string();
        if let Some(win) = w.upgrade() {
            if t.starts_with("magnet:") {
                win.global::<App>().set_show_magnet(false);
                m2.begin_add(Source::Magnet(t));
            } else if t.starts_with("http://") || t.starts_with("https://") {
                win.global::<App>().set_show_magnet(false);
                m2.paste_link(t);
                win.global::<App>().set_view(ss("inbox"));
            } else {
                notice(&win, crate::i18n::t("That isn't a link Clepsidra can download."));
            }
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_pause(move || {
        if let Some(win) = w.upgrade() {
            m2.pause(&win.global::<App>().get_selected());
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_resume(move || {
        if let Some(win) = w.upgrade() {
            m2.resume(&win.global::<App>().get_selected());
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_remove(move |delete| {
        if let Some(win) = w.upgrade() {
            let app = win.global::<App>();
            m2.remove(&app.get_selected(), delete);
            app.set_selected(ss(""));
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_open_folder(move || {
        if let Some(win) = w.upgrade() {
            if let Some(dir) = m2.save_dir_of(&win.global::<App>().get_selected()) {
                let target = if dir.exists() { dir } else { dir.parent().map(PathBuf::from).unwrap_or(dir) };
                if let Err(e) = open::that_detached(&target) {
                    notice(&win, tf("Could not open the folder: {}", &[&e]));
                }
            }
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_toggle_alt(move || {
        let on = m2.toggle_alt();
        if let Some(win) = w.upgrade() {
            win.global::<App>().set_alt_on(on);
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_set_theme(move |dark| {
        if let Some(win) = w.upgrade() {
            win.global::<Theme>().set_dark(dark);
            let mut c = m2.config();
            c.theme = if dark { "dark".into() } else { "light".into() };
            m2.apply_config(c);
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_set_language(move |code| {
        if let Some(win) = w.upgrade() {
            let lang = crate::i18n::apply(&code);
            win.global::<App>().set_language(ss(lang.code()));
            let mut c = m2.config();
            c.language = lang.code().into();
            m2.apply_config(c.clone());
            load_settings(&win, &c, &m2);
            render_add(&win, &m2, &st2);
            refresh(&win, &m2, &st2);
            refresh_details(&win, &m2, true);
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_toggle_file(move |index, wanted| {
        if let Some(win) = w.upgrade() {
            m2.set_wanted(&win.global::<App>().get_selected(), index as usize, wanted);
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_apply_limit(move |down, up| {
        if let Some(win) = w.upgrade() {
            match (fmt::parse_mbs(&down), fmt::parse_mbs(&up)) {
                (Some(d), Some(u)) => {
                    m2.set_item_limit(&win.global::<App>().get_selected(), d, u);
                    notice(&win, t("Limit applied."));
                }
                _ => notice(&win, t("Type a number in MB/s, or Unlimited.")),
            }
        }
    });
}

fn init_add_defaults(win: &AppWindow, cfg: &Config) {
    let app = win.global::<App>();
    app.set_add_save(ss(cfg.download_dir.display().to_string()));
    app.set_add_cleanup(cfg.torbox_cleanup);
    app.set_add_start(true);
    app.set_add_extract(false);
    app.set_add_del_archive(true);
    app.set_add_editing(-1);
}

fn render_add(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();
    let cfg = m.config();
    let mut s = st.borrow_mut();
    let Some(a) = s.add.as_mut() else { return };
    let p = &a.preview;

    // Keep the name field in sync until the user edits it.
    let cur_name = app.get_add_name().to_string();
    if cur_name.is_empty() || cur_name == a.name_touched_from {
        app.set_add_name(ss(&p.name));
        a.name_touched_from = p.name.clone();
    }
    app.set_add_source(ss(if p.from_magnet { t("from magnet link") } else { t("from .torrent file") }));

    let total: u64 = p.files.iter().map(|f| f.size).sum();
    let mut meta = Vec::new();
    if !p.files.is_empty() {
        meta.push(if p.files.len() == 1 { t("1 file") } else { tf("{} files", &[&p.files.len()]) });
        meta.push(tf("{} total", &[&fmt::bytes(total)]));
    }
    if let Some(h) = &p.info_hash {
        meta.push(tf("Hash {}…{}", &[& &h[..8.min(h.len())], &&h[h.len().saturating_sub(8)..]]));
    }
    if p.resolving {
        meta.push(t("fetching file list from peers…"));
    } else if !p.has_metadata && !p.files.is_empty() {
        meta.push(t("file list from Torbox"));
    }
    app.set_add_meta(ss(meta.join("   ·   ")));
    app.set_add_resolving(p.resolving);
    app.set_add_note(ss(match (&p.meta_error, p.resolving) {
        (_, true) => t("You can add it now: every file will be downloaded, and you can untick files later in the Files tab."),
        (Some(e), _) => format!("{e} {}", t("You can still add it; the file list appears once peers answer.")),
        _ => String::new(),
    }));
    app.set_add_rows(model(a.rows()));
    app.set_add_has_archives(p.files.iter().any(|f| is_archive(&f.path)));

    // Torbox block
    let has_key = !matches!(p.cache, CacheState::NoKey);
    if !a.tb_touched {
        app.set_add_tb(has_key && cfg.torbox_default_yes);
    }
    let tb = app.get_add_tb() && has_key;
    app.set_add_tb_enabled(has_key);
    let (kind, title, body) = if !has_key {
        ("paused", t("Torbox not connected"), t("Add your API key in Settings to use Torbox."))
    } else if !tb {
        ("paused", t("Peer-to-peer download"), t("Downloads straight from the swarm, like any torrent."))
    } else {
        match &p.cache {
            CacheState::Cached => (
                "seed",
                t("Cached on Torbox"),
                tf("Starts right away over HTTP with up to {} parallel streams.", &[&cfg.torbox_streams]),
            ),
            CacheState::NotCached => (
                "wait",
                t("Not cached on Torbox yet"),
                tf(
                    "Torbox fetches it first and the torrent waits here. When Torbox is done you get a prompt, and it starts on its own after {} seconds.",
                    &[&cfg.torbox_countdown_secs],
                ),
            ),
            CacheState::Error(e) => ("err", t("Couldn't check Torbox"), e.clone()),
            _ => ("paused", t("Checking Torbox…"), t("Looking up whether Torbox already has it.")),
        }
    };
    app.set_add_tb_kind(ss(kind));
    app.set_add_tb_title(ss(title));
    app.set_add_tb_body(ss(body));
    app.set_add_cta(ss(t(if !tb {
        "Add torrent"
    } else if p.cache == CacheState::Cached {
        "Add · download from Torbox"
    } else {
        "Add · send to Torbox"
    })));

    let sel: u64 = p.files.iter().zip(&a.wanted).filter(|(_, w)| **w).map(|(f, _)| f.size).sum();
    let n = a.wanted.iter().filter(|w| **w).count();
    let free = fs4::available_space(PathBuf::from(app.get_add_save().as_str())).ok();
    let mut sum = if p.files.is_empty() {
        t("All files")
    } else if n == 1 {
        tf("Selected {} of {} · 1 file", &[&fmt::bytes(sel), &fmt::bytes(total)])
    } else {
        tf("Selected {} of {} · {} files", &[&fmt::bytes(sel), &fmt::bytes(total), &n])
    };
    if let Some(f) = free {
        sum.push_str(&format!(" · {}", tf("{} free", &[&fmt::bytes(f)])));
    }
    app.set_add_sum(ss(sum));
    app.set_add_can_confirm(p.files.is_empty() || n > 0);
}

fn close_add(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();
    app.set_add_open(false);
    app.set_add_name(ss(""));
    st.borrow_mut().add = None;
    let next = PENDING.with(|p| p.borrow_mut().pop_front());
    if let Some(src) = next {
        m.begin_add(src);
    }
}

fn wire_add(win: &AppWindow, m: &Arc<Manager>, st: &Rc<RefCell<UiState>>) {
    let app = win.global::<App>();

    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_add_toggle(move |id, on| {
        if let Some(win) = w.upgrade() {
            if let Some(a) = st2.borrow_mut().add.as_mut() {
                if let Some(node) = a.nodes.get(id as usize) {
                    let idx = match node.file {
                        Some(i) => vec![i],
                        None => a.files_under(&node.prefix.clone()),
                    };
                    for i in idx {
                        a.wanted[i] = on;
                    }
                }
            }
            render_add(&win, &m2, &st2);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_add_select(move |mode| {
        if let Some(win) = w.upgrade() {
            if let Some(a) = st2.borrow_mut().add.as_mut() {
                for (i, f) in a.preview.files.iter().enumerate() {
                    a.wanted[i] = match mode.as_str() {
                        "all" => true,
                        "none" => false,
                        _ => VIDEO.contains(&ext(&f.path).as_str()),
                    };
                }
            }
            render_add(&win, &m2, &st2);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_add_rename(move |id, text| {
        if let Some(win) = w.upgrade() {
            let t = text.trim().to_string();
            if let Some(a) = st2.borrow_mut().add.as_mut() {
                if let Some(node) = a.nodes.get(id as usize) {
                    let orig = node.name.clone();
                    let key = node.prefix.clone();
                    let map = if node.dir { &mut a.dir_renames } else { &mut a.file_renames };
                    if t.is_empty() || t == orig {
                        map.remove(&key);
                    } else {
                        map.insert(key, sanitize_name(&t));
                    }
                }
            }
            win.global::<App>().set_add_editing(-1);
            render_add(&win, &m2, &st2);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_add_browse(move || {
        let w = w.clone();
        let task = rfd::AsyncFileDialog::new().set_title(t("Save to")).pick_folder();
        m2.rt.spawn(async move {
            if let Some(folder) = task.await {
                let path = folder.path().display().to_string();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(win) = w.upgrade() {
                        win.global::<App>().set_add_save(ss(path));
                    }
                });
            }
        });
    });

    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_add_tb_changed(move |v| {
        if let Some(win) = w.upgrade() {
            if let Some(a) = st2.borrow_mut().add.as_mut() {
                a.tb_touched = true;
            }
            win.global::<App>().set_add_tb(v);
            render_add(&win, &m2, &st2);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_add_cancel(move || {
        if let Some(win) = w.upgrade() {
            if let Some(a) = st2.borrow().add.as_ref() {
                m2.cancel_add(a.preview.token);
            }
            close_add(&win, &m2, &st2);
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    let st2 = st.clone();
    app.on_add_confirm(move || {
        let Some(win) = w.upgrade() else { return };
        let app = win.global::<App>();
        let req = {
            let s = st2.borrow();
            let Some(a) = s.add.as_ref() else { return };
            let files = a
                .preview
                .files
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let fp = a.final_path(i);
                    AddFile {
                        index: f.index,
                        path: f.path.clone(),
                        size: f.size,
                        wanted: a.wanted[i],
                        rename: (fp != f.path).then_some(fp),
                    }
                })
                .collect();
            let save = app.get_add_save().to_string();
            AddRequest {
                token: a.preview.token,
                name: app.get_add_name().to_string(),
                save_dir: if save.trim().is_empty() { m2.config().download_dir } else { PathBuf::from(save.trim()) },
                files,
                use_torbox: app.get_add_tb() && app.get_add_tb_enabled(),
                cleanup: app.get_add_cleanup(),
                start_now: app.get_add_start(),
                extract: app.get_add_extract(),
                delete_archive: app.get_add_del_archive(),
            }
        };
        m2.commit_add(req);
        close_add(&win, &m2, &st2);
    });
}

fn load_settings(win: &AppWindow, c: &Config, m: &Arc<Manager>) {
    let app = win.global::<App>();
    app.set_s_download_dir(ss(c.download_dir.display().to_string()));
    app.set_s_watch_dir(ss(c.watch_dir.as_ref().map(|p| p.display().to_string()).unwrap_or_default()));
    app.set_s_lim_down(ss(fmt::mbs_text(c.limit_down_mbs)));
    app.set_s_lim_up(ss(fmt::mbs_text(c.limit_up_mbs)));
    app.set_s_alt_down(ss(fmt::mbs_text(c.alt_down_mbs)));
    app.set_s_alt_up(ss(fmt::mbs_text(c.alt_up_mbs)));
    app.set_s_ratio(ss(format!("{:.1}", c.seed_ratio)));
    app.set_s_tb_key(ss(m.torbox_key()));
    app.set_s_tb_status(ss(t(if m.torbox_key().is_empty() { "Not connected" } else { "Key saved" })));
    app.set_s_tb_ok(!m.torbox_key().is_empty());
    app.set_s_tb_default_yes(c.torbox_default_yes);
    app.set_s_countdown(ss(c.torbox_countdown_secs.to_string()));
    app.set_s_streams(ss(c.torbox_streams.to_string()));
    app.set_s_cleanup(c.torbox_cleanup);
    app.set_s_magnets(c.handle_magnets);
    app.set_s_torrents(c.handle_torrent_files);
    app.set_s_close_tray(c.close_to_tray);
    app.set_s_tray_speed(c.tray_speed);
    app.set_s_autostart(c.start_with_windows);
    app.set_s_port(ss(c.listen_port.to_string()));
    app.set_s_error(ss(""));
    crate::ui_more::load_settings(win, c, m);
}

fn wire_settings(win: &AppWindow, m: &Arc<Manager>) {
    let app = win.global::<App>();

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_s_save(move || {
        let Some(win) = w.upgrade() else { return };
        let app = win.global::<App>();
        let mut c = m2.config();
        let bad = |what: &str| tf("Check “{}”: it should be a number.", &[&t(what)]);
        let parse = |s: SharedString| fmt::parse_mbs(&s);
        let res: Result<(), String> = (|| {
            c.download_dir = PathBuf::from(app.get_s_download_dir().trim());
            let wd = app.get_s_watch_dir().trim().to_string();
            c.watch_dir = (!wd.is_empty()).then(|| PathBuf::from(wd));
            c.limit_down_mbs = parse(app.get_s_lim_down()).ok_or_else(|| bad("Normal download"))?;
            c.limit_up_mbs = parse(app.get_s_lim_up()).ok_or_else(|| bad("Normal upload"))?;
            c.alt_down_mbs = parse(app.get_s_alt_down()).ok_or_else(|| bad("Alt download"))?;
            c.alt_up_mbs = parse(app.get_s_alt_up()).ok_or_else(|| bad("Alt upload"))?;
            c.seed_ratio = app.get_s_ratio().trim().replace(',', ".").parse().map_err(|_| bad("Keep seeding until"))?;
            c.torbox_countdown_secs = app.get_s_countdown().trim().parse::<u32>().map_err(|_| bad("Auto-start after"))?.clamp(1, 300);
            c.torbox_streams = app.get_s_streams().trim().parse::<u32>().map_err(|_| bad("Parallel streams"))?.clamp(1, 64);
            c.listen_port = app.get_s_port().trim().parse().map_err(|_| bad("Listening port"))?;
            c.torbox_default_yes = app.get_s_tb_default_yes();
            c.torbox_cleanup = app.get_s_cleanup();
            c.handle_magnets = app.get_s_magnets();
            c.handle_torrent_files = app.get_s_torrents();
            c.close_to_tray = app.get_s_close_tray();
            c.tray_speed = app.get_s_tray_speed();
            c.start_with_windows = app.get_s_autostart();
            crate::ui_more::save_settings(&app, &mut c)?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                if let Err(e) = std::fs::create_dir_all(&c.download_dir) {
                    app.set_s_error(ss(tf("Can't use that download folder: {}", &[&e])));
                    return;
                }
                m2.apply_config(c.clone());
                load_settings(&win, &c, &m2);
                notice(&win, t("Settings saved."));
            }
            Err(e) => app.set_s_error(ss(e)),
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_s_restore(move || {
        if let Some(win) = w.upgrade() {
            let mut c = Config::default();
            c.theme = m2.config().theme;
            c.language = m2.config().language;
            load_settings(&win, &c, &m2);
        }
    });

    let browse = |setter: fn(&App, SharedString)| {
        let w = win.as_weak();
        let m2 = m.clone();
        move || {
            let w = w.clone();
            let task = rfd::AsyncFileDialog::new().pick_folder();
            m2.rt.spawn(async move {
                if let Some(f) = task.await {
                    let p = f.path().display().to_string();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(win) = w.upgrade() {
                            setter(&win.global::<App>(), ss(p));
                        }
                    });
                }
            });
        }
    };
    app.on_s_browse_download(browse(|a, v| a.set_s_download_dir(v)));
    app.on_s_browse_watch(browse(|a, v| a.set_s_watch_dir(v)));

    let w = win.as_weak();
    app.on_s_clear_watch(move || {
        if let Some(win) = w.upgrade() {
            win.global::<App>().set_s_watch_dir(ss(""));
        }
    });

    let w = win.as_weak();
    let m2 = m.clone();
    app.on_s_test_key(move || {
        let Some(win) = w.upgrade() else { return };
        let app = win.global::<App>();
        let key = app.get_s_tb_key().to_string();
        app.set_s_tb_status(ss(t("Checking…")));
        app.set_s_tb_ok(false);
        let w = w.clone();
        let m3 = m2.clone();
        m2.rt.spawn(async move {
            let res = m3.set_torbox_key(key).await;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(win) = w.upgrade() {
                    let app = win.global::<App>();
                    match res {
                        Ok(s) => {
                            app.set_s_tb_ok(!app.get_s_tb_key().is_empty());
                            app.set_s_tb_status(ss(s));
                        }
                        Err(e) => {
                            app.set_s_tb_ok(false);
                            app.set_s_tb_status(ss(e));
                        }
                    }
                }
            });
        });
    });
}

fn quit(m: &Arc<Manager>) {
    let m2 = m.clone();
    m.rt.spawn(async move {
        m2.shutdown().await;
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
    });
}

fn wire_window(win: &AppWindow, m: &Arc<Manager>) {
    let app = win.global::<App>();
    let w = win.as_weak();
    app.on_win_min(move || {
        if let Some(win) = w.upgrade() {
            win.window().set_minimized(true);
        }
    });
    let w = win.as_weak();
    app.on_win_max(move || {
        if let Some(win) = w.upgrade() {
            let max = win.window().is_maximized();
            win.window().set_maximized(!max);
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    app.on_win_close(move || {
        if m2.config().close_to_tray {
            if let Some(win) = w.upgrade() {
                let _ = win.hide();
            }
        } else {
            quit(&m2);
        }
    });
    let w = win.as_weak();
    app.on_start_resize(move |dir| {
        use slint::winit_030::{WinitWindowAccessor, winit::window::ResizeDirection as R};
        let d = match dir {
            0 => R::North,
            1 => R::South,
            2 => R::West,
            3 => R::East,
            4 => R::NorthWest,
            5 => R::NorthEast,
            6 => R::SouthWest,
            _ => R::SouthEast,
        };
        if let Some(win) = w.upgrade() {
            win.window().with_winit_window(|ww| {
                let _ = ww.drag_resize_window(d);
            });
        }
    });
    let m2 = m.clone();
    win.window().on_close_requested(move || {
        if m2.config().close_to_tray {
            slint::CloseRequestResponse::HideWindow
        } else {
            quit(&m2);
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}

fn wire_tray(tray: &Tray, win: &AppWindow, m: &Arc<Manager>) {
    let w = win.as_weak();
    tray.on_show_app(move || {
        if let Some(win) = w.upgrade() {
            show_main(&win);
        }
    });
    let w = win.as_weak();
    let m2 = m.clone();
    tray.on_toggle_alt(move || {
        let on = m2.toggle_alt();
        if let Some(win) = w.upgrade() {
            win.global::<App>().set_alt_on(on);
        }
    });
    let m2 = m.clone();
    tray.on_pause_all(move || m2.pause_all());
    let m2 = m.clone();
    tray.on_resume_all(move || m2.resume_all());
    let m2 = m.clone();
    tray.on_quit(move || quit(&m2));
}
