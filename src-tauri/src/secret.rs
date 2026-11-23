use glance_core::{accept_session_token, DEFAULT_BASE_URL};

const SERVICE: &str = "com.huayanpei.family-wealth";

fn entry(base: &str) -> Result<keyring::Entry, keyring::Error> {
    let account = if base == DEFAULT_BASE_URL {
        "session"
    } else {
        base
    };
    keyring::Entry::new(SERVICE, account)
}

pub fn load_token(base: &str) -> Option<String> {
    let value = entry(base).ok()?.get_password().ok()?;
    accept_session_token(&value).ok()
}

pub fn save_token(base: &str, token: &str) -> bool {
    entry(base)
        .and_then(|entry| entry.set_password(token))
        .is_ok()
}

pub fn clear_token(base: &str) -> bool {
    matches!(
        entry(base).and_then(|entry| entry.delete_password()),
        Ok(()) | Err(keyring::Error::NoEntry)
    )
}
