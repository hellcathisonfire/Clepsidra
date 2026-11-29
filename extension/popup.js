const $ = (id) => document.getElementById(id);
const send = (msg) => new Promise((ok) => { try { chrome.runtime.sendMessage(msg, (r) => ok(r || {})); } catch (_) { ok({}); } });
let tab = null;

function host(u) { try { return new URL(u).hostname.replace(/^www\./, ""); } catch (_) { return ""; } }

function setName() {
  const ua = navigator.userAgent;
  const brands = (navigator.userAgentData && navigator.userAgentData.brands) || [];
  let n = /Firefox\//.test(ua) ? "Firefox" : (brands.find((b) => ["Helium", "Brave", "Vivaldi", "Opera"].includes(b.brand)) || {}).brand || (/Edg\//.test(ua) ? "Edge" : "Helium");
  document.querySelectorAll(".bname").forEach((e) => (e.textContent = n));
}

function render(st, today) {
  const running = !!(st && st.ok);
  const ok = running && !!st.paired;
  document.body.classList.toggle("on", ok);
  document.body.classList.toggle("off", !ok);
  $("status").textContent = ok ? "Connected" : running ? "Waiting for you" : "Not running";
  $("off").hidden = running;
  $("pair").hidden = !running || ok;
  $("on").hidden = !ok;
  if (ok && st.data) $("takeover").checked = !!st.data.takeover;
  const site = tab ? host(tab.url) : "";
  $("site").textContent = site;
  const ex = ok && st.data && (st.data.excluded || []).includes(site);
  $("exclude").checked = !!ex;
  const rows = (ok && st.data && st.data.recent && st.data.recent.length ? st.data.recent : (today && today.items) || []).slice(0, 4);
  $("recent").hidden = rows.length === 0;
  const ul = $("items");
  const html = rows.map((r) => {
    const p = typeof r.progress === "number" ? r.progress : 1;
    const info = r.info || "";
    const speed = r.speed_text || (p >= 1 ? "done" : "");
    return `<li><span class="n"></span><span class="i"><span class="bar"><b style="transform:scaleX(${p})"></b></span><span>${Math.round(p * 100)}%</span><span>${speed}</span></span></li>`;
  });
  if (ul.children.length !== rows.length) ul.innerHTML = html.join("");
  rows.forEach((r, i) => {
    const li = ul.children[i];
    li.querySelector(".n").textContent = r.name;
    li.querySelector(".n").title = r.info || r.name;
    const p = typeof r.progress === "number" ? r.progress : 1;
    li.querySelector("b").style.transform = `scaleX(${p})`;
    const spans = li.querySelectorAll(".i > span");
    spans[1].textContent = Math.round(p * 100) + "%";
    spans[2].textContent = r.speed_text || (p >= 1 ? "done" : "");
  });
}

async function init() {
  setName();
  // Draw the last known state at once, so the popup opens in its final size
  // and only animates in — no jump when the live state arrives.
  const { last, today } = await chrome.storage.local.get(["last", "today"]);
  [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const media = tab && /^https?:/.test(tab.url) ? (await send({ type: "isMedia", url: tab.url })).media : false;
  if (media) {
    $("page").hidden = false;
    $("ptitle").textContent = (tab.title || "").replace(/ - YouTube$/, "");
    $("phost").textContent = host(tab.url);
  }
  render(last, today);
  requestAnimationFrame(() => document.body.classList.remove("booting"));

  const live = await send({ type: "state" });
  render(live, today);
  if (!live.ok || !live.paired) $("page").hidden = true;
  setInterval(async () => render(await send({ type: "state" }), today), 1500);
}

$("takeover").addEventListener("change", (e) => send({ type: "takeover", on: e.target.checked }));
$("exclude").addEventListener("change", (e) => send({ type: "exclude", site: host(tab && tab.url), excluded: e.target.checked }));
for (const [id, audio] of [["video", false], ["audio", true]]) {
  $(id).addEventListener("click", async (e) => {
    const b = e.currentTarget;
    const r = await send({ type: "media", url: tab.url, audio });
    if (r && r.ok) {
      b.classList.add("done");
      b.textContent = "Sent ✓";
      $("sent").textContent = "It's waiting in Ready to start in Clepsidra.";
    }
  });
}
$("open").addEventListener("click", async () => {
  // Registered by Clepsidra; the browser asks once before opening it.
  await chrome.tabs.update({ url: "clepsidra://open" });
  window.close();
});

init();
