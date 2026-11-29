//! Torbox API key storage in the OS credential store
//! (Windows Credential Manager on Windows).

const SERVICE: &str = "Clepsidra";
const ACCOUNT: &str = "torbox-api-key";

fn entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, ACCOUNT)
}

pub fn load_cobalt_key() -> Option<String> {
    keyring::Entry::new(SERVICE, "cobalt-api-key").and_then(|e| e.get_password()).ok().filter(|k| !k.trim().is_empty())
}

pub fn store_cobalt_key(key: &str) -> anyhow::Result<()> {
    let e = keyring::Entry::new(SERVICE, "cobalt-api-key")?;
    if key.trim().is_empty() {
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.into()),
        }
    } else {
        e.set_password(key.trim())?;
        Ok(())
    }
}

pub fn load_torbox_key() -> Option<String> {
    entry()
        .and_then(|e| e.get_password())
        .ok()
        .filter(|k| !k.trim().is_empty())
}

pub fn store_torbox_key(key: &str) -> anyhow::Result<()> {
    let e = entry()?;
    if key.trim().is_empty() {
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.into()),
        }
    } else {
        e.set_password(key.trim())?;
        Ok(())
    }
}
