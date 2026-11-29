//! Watches copied links. Only single links are looked at; any other text is
//! ignored and never kept.

use std::sync::Arc;
use std::time::Duration;

use crate::manager::Manager;

pub fn spawn(m: Arc<Manager>) {
    std::thread::Builder::new()
        .name("clepsidra-clipboard".into())
        .spawn(move || {
            let mut cb = None;
            let mut last_hash = 0u64;
            let mut first = true;
            loop {
                std::thread::sleep(Duration::from_millis(700));
                if !m.config().clipboard_watch {
                    first = true;
                    continue;
                }
                if cb.is_none() {
                    cb = arboard::Clipboard::new().ok();
                    if cb.is_none() {
                        std::thread::sleep(Duration::from_secs(5));
                        continue;
                    }
                }
                let Some(text) = cb.as_mut().and_then(|c| c.get_text().ok()) else { continue };
                // Compare a hash, so the text itself isn't held on to.
                let h = {
                    use std::hash::{Hash, Hasher};
                    let mut s = std::collections::hash_map::DefaultHasher::new();
                    text.hash(&mut s);
                    s.finish()
                };
                if h == last_hash {
                    continue;
                }
                last_hash = h;
                // Whatever was on the clipboard when the app started isn't "just copied".
                if std::mem::take(&mut first) {
                    continue;
                }
                if let Some(url) = super::classify::single_link(&text) {
                    if super::classify::classify(&url).is_some() {
                        let m2 = m.clone();
                        m.rt.spawn(async move { m2.clipboard_link(url) });
                    }
                }
                drop(text);
            }
        })
        .ok();
}
