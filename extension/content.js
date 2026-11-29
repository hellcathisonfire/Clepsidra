// Holding Alt while clicking a link keeps that one download in the browser.
addEventListener("mousedown", (e) => {
  if (e.altKey) {
    try { chrome.runtime.sendMessage({ type: "alt" }); } catch (_) {}
  }
}, true);
