//! Interface language: English, Portuguese (Brazil) and Spanish.
//!
//! Strings in `.slint` files are translated by Slint itself (`@tr`, bundled
//! from `translations/<lang>/LC_MESSAGES/clepsidra.po`). Strings built in Rust go
//! through [`t`] / [`tf`], backed by the table in `i18n_table.rs`. Both are
//! generated from `translations/strings.json` by `tools/gen_i18n.py`.

use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};

#[path = "i18n_table.rs"]
mod table;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En = 0,
    Pt = 1,
    Es = 2,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Pt => "pt",
            Lang::Es => "es",
        }
    }
    pub fn from_code(s: &str) -> Option<Lang> {
        match s.to_ascii_lowercase().get(..2) {
            Some("en") => Some(Lang::En),
            Some("pt") => Some(Lang::Pt),
            Some("es") => Some(Lang::Es),
            _ => None,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::Pt,
        2 => Lang::Es,
        _ => Lang::En,
    }
}

/// Resolve the setting ("auto", "en", "pt", "es") and make it current.
pub fn apply(setting: &str) -> Lang {
    let lang = Lang::from_code(setting).unwrap_or_else(system_language);
    CURRENT.store(lang as u8, Ordering::Relaxed);
    let _ = slint::select_bundled_translation(lang.code());
    lang
}

/// The operating system's interface language, if it's one we have.
pub fn system_language() -> Lang {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let id = unsafe { GetUserDefaultUILanguage() };
        match id & 0x3ff {
            0x16 => return Lang::Pt,
            0x0a => return Lang::Es,
            _ => return Lang::En,
        }
    }
    #[allow(unreachable_code)]
    {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(v) = std::env::var(var) {
                if let Some(l) = Lang::from_code(&v) {
                    return l;
                }
            }
        }
        Lang::En
    }
}

/// Translate a fixed English string.
pub fn t(s: &str) -> String {
    match current() {
        Lang::En => s.to_string(),
        l => table::lookup(l as u8, s).unwrap_or(s).to_string(),
    }
}

/// Translate a template and fill each `{}` with the next argument.
pub fn tf(template: &str, args: &[&dyn Display]) -> String {
    let tr = t(template);
    let mut out = String::with_capacity(tr.len() + 16);
    let mut it = args.iter();
    let mut rest = tr.as_str();
    while let Some(pos) = rest.find("{}") {
        out.push_str(&rest[..pos]);
        match it.next() {
            Some(a) => out.push_str(&a.to_string()),
            None => out.push_str("{}"),
        }
        rest = &rest[pos + 2..];
    }
    out.push_str(rest);
    out
}

/// Short month names for dates.
pub fn month(m: u32) -> &'static str {
    const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const PT: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    const ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
    let i = (m.clamp(1, 12) - 1) as usize;
    match current() {
        Lang::En => EN[i],
        Lang::Pt => PT[i],
        Lang::Es => ES[i],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fills_templates() {
        assert_eq!(tf("{} of {}", &[&1, &"two"]), "1 of two");
        assert_eq!(Lang::from_code("pt-BR"), Some(Lang::Pt));
    }
}
