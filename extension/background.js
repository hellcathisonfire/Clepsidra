// Clepsidra browser extension: hands downloads to the Clepsidra app on this PC.
// It only ever talks to 127.0.0.1. If Clepsidra isn't running, nothing changes.

const API = "http://127.0.0.1:47614";
const MEDIA_HOSTS = ["youtube.com", "youtu.be", "x.com", "twitter.com", "reddit.com", "v.redd.it", "instagram.com",
  "tiktok.com", "vimeo.com", "twitch.tv", "soundcloud.com", "bandcamp.com", "dailymotion.com", "bsky.app",
  "facebook.com", "streamable.com", "bilibili.com"];

let state = { ok: false, paired: false, at: 0, data: null };
let cid = null;

// A random id for this browser, approved once in Clepsidra. Other extensions
// can't read it, so they can't talk to Clepsidra in our name.
async function clientId() {
  if (cid) return cid;
  const { id } = await chrome.storage.local.get("id");
  if (id) return (cid = id);
  const b = new Uint8Array(24);
  crypto.getRandomValues(b);
  cid = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  await chrome.storage.local.set({ id: cid });
  return cid;
}
let altUntil = 0;
const passThrough = new Set();

function browserName() {
  const ua = navigator.userAgent;
  if (/Firefox\//.test(ua)) return "Firefox";
  const brands = (navigator.userAgentData && navigator.userAgentData.brands) || [];
  const known = ["Helium", "Brave", "Vivaldi", "Opera", "Microsoft Edge", "Google Chrome"];
  for (const k of known) if (brands.some((b) => b.brand === k)) return k.replace("Microsoft ", "").replace("Google ", "");
  if (/Edg\//.test(ua)) return "Edge";
  if (/OPR\//.test(ua)) return "Opera";
  if (/Vivaldi/.test(ua)) return "Vivaldi";
  return "Helium";
}

async function call(path, body) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), 2500);
  try {
    const r = await fetch(API + path, {
      method: body ? "POST" : "GET",
      headers: { "Content-Type": "application/json", "X-Clepsidra": "1", "X-Clepsidra-Id": await clientId() },
      body: body ? JSON.stringify({ browser: browserName(), ...body }) : undefined,
      signal: ctl.signal,
    });
    if (r.status === 401) return { paired: false };
    if (!r.ok) throw new Error("HTTP " + r.status);
    return await r.json();
  } finally {
    clearTimeout(timer);
  }
}

async function ping() {
  try {
    const d = await call("/v1/ping?browser=" + encodeURIComponent(browserName()));
    if (d.paired) {
      state = { ok: true, paired: true, at: Date.now(), data: d };
    } else {
      // Running, but this browser isn't approved yet: ask (Clepsidra shows a notification).
      try { await call("/v1/pair", {}); } catch (_) {}
      state = { ok: true, paired: false, at: Date.now(), data: null };
    }
  } catch (_) {
    state = { ok: false, paired: false, at: Date.now(), data: null };
  }
  chrome.storage.local.set({ last: state });
  badge();
  return state;
}

function badge() {
  try {
    chrome.action.setBadgeText({ text: state.ok && state.paired ? "" : state.ok ? "?" : "off" });
    chrome.action.setBadgeBackgroundColor({ color: "#4A4D54" });
  } catch (_) {}
}

function hostOf(u) {
  try { return new URL(u).hostname.replace(/^www\./, "").toLowerCase(); } catch (_) { return ""; }
}

function excluded(list, ...urls) {
  const hosts = urls.map(hostOf).filter(Boolean);
  return (list || []).some((e) => {
    e = String(e).trim().replace(/^www\./, "").toLowerCase();
    return e && hosts.some((h) => h === e || h.endsWith("." + e));
  });
}

async function cookiesFor(url) {
  try {
    const list = await chrome.cookies.getAll({ url });
    return list.map((c) => c.name + "=" + c.value).join("; ");
  } catch (_) {
    return "";
  }
}

async function remember(name) {
  const day = new Date().toDateString();
  const { today } = await chrome.storage.local.get("today");
  const t = today && today.day === day ? today : { day, items: [] };
  t.items.unshift({ name, at: Date.now() });
  t.items = t.items.slice(0, 6);
  chrome.storage.local.set({ today: t });
}

async function handle(item) {
  const url = item.finalUrl || item.url;
  if (!/^https?:/i.test(url)) return false;
  if (passThrough.has(url)) { passThrough.delete(url); return false; }
  if (Date.now() < altUntil) return false;
  const st = state.ok && Date.now() - state.at < 15000 ? state : await ping();
  if (!st.ok || !st.paired || !st.data || !st.data.takeover) return false;
  const { local } = await chrome.storage.local.get("local");
  const localExcluded = (local && local.excluded) || [];
  if (excluded([...(st.data.excluded || []), ...localExcluded], url, item.referrer)) return false;
  const name = (item.filename || "").split(/[\\/]/).pop() || decodeURIComponent((new URL(url).pathname.split("/").pop() || ""));
  const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize > 0 ? item.fileSize : -1;
  const torrent = /\.torrent$/i.test(name) || item.mime === "application/x-bittorrent";
  if (!torrent && size > 0 && size < (st.data.min_bytes || 0)) return false;
  let r;
  try {
    r = await call("/v1/download", {
      url, filename: name, size, referrer: item.referrer || "", mime: item.mime || "",
      cookies: await cookiesFor(url), user_agent: navigator.userAgent,
    });
  } catch (_) {
    return false;
  }
  if (!r || !r.taken) return false;
  try { await chrome.downloads.cancel(item.id); } catch (_) {}
  try { await chrome.downloads.erase({ id: item.id }); } catch (_) {}
  remember(name);
  return true;
}

if (chrome.downloads.onDeterminingFilename) {
  // Chromium: the name and size are known here, before anything is written.
  chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
    handle(item).then((taken) => { if (!taken) suggest(); }).catch(() => suggest());
    return true;
  });
} else {
  chrome.downloads.onCreated.addListener((item) => { handle(item); });
}

chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
  (async () => {
    switch (msg && msg.type) {
      case "alt": altUntil = Date.now() + 4000; reply({}); break;
      case "state": reply(await ping()); break;
      case "media": try { reply(await call("/v1/media", { url: msg.url, audio: !!msg.audio })); } catch (e) { reply({ ok: false }); } break;
      case "takeover": try { reply(await call("/v1/takeover", { on: !!msg.on })); } catch (e) { reply({ ok: false }); } break;
      case "exclude": {
        try { await call("/v1/exclude", { site: msg.site, excluded: !!msg.excluded }); } catch (_) {}
        const { local } = await chrome.storage.local.get("local");
        const l = local || { excluded: [] };
        l.excluded = (l.excluded || []).filter((s) => s !== msg.site);
        if (msg.excluded) l.excluded.push(msg.site);
        await chrome.storage.local.set({ local: l });
        reply({ ok: true });
        break;
      }
      case "show": try { reply(await call("/v1/show", {})); } catch (e) { reply({ ok: false }); } break;
      case "isMedia": reply({ media: MEDIA_HOSTS.some((h) => { const x = hostOf(msg.url); return x === h || x.endsWith("." + h); }) }); break;
      default: reply({});
    }
  })();
  return true;
});

ping();
setInterval(ping, 30000);
