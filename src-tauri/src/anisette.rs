use std::future::Future;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

use crate::error::AppError;

pub const DEFAULT_SERVERS: &[&str] = &[
    "mac-ani.jkcoxson.com",
    "ani.iloader.app",
    "new.ani.sidestore.io",
    "ani3.stikstore.app",
    "ani2.iloader.app",
];

const LAST_GOOD_KEY: &str = "anisette.lastGood";

/// Order in which to try servers. A custom server is used alone (the user chose it);
/// otherwise the last server that worked goes first, then the rest without duplicates.
pub fn ordered_servers(last_good: Option<&str>, custom: Option<&str>) -> Vec<String> {
    if let Some(c) = custom.map(str::trim).filter(|c| !c.is_empty()) {
        return vec![c.to_string()];
    }
    let mut out: Vec<String> = Vec::with_capacity(DEFAULT_SERVERS.len());
    if let Some(l) = last_good.map(str::trim).filter(|l| !l.is_empty()) {
        out.push(l.to_string());
    }
    for s in DEFAULT_SERVERS {
        if !out.iter().any(|o| o == s) {
            out.push((*s).to_string());
        }
    }
    out
}

fn has_word_adi(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.match_indices("ADI").any(|(i, _)| {
        let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let after_ok = bytes.get(i + 3).is_none_or(|b| !b.is_ascii_alphanumeric());
        before_ok && after_ok
    })
}

/// True when the failure is about the anisette helper (so another server may work),
/// as opposed to the account itself (wrong password, locked, ...), which must not be retried.
pub fn is_anisette_failure(err: &AppError) -> bool {
    match err {
        AppError::Anisette(_) => return true,
        AppError::Auth(_)
        | AppError::AccountLocked(_)
        | AppError::Underage(_)
        | AppError::Developer(_)
        | AppError::NotEnoughAppIds(_)
        | AppError::MaxApps(_)
        | AppError::Canceled(_)
        | AppError::Keyring(_)
        | AppError::KeyringWithMessage(..) => return false,
        _ => {}
    }
    let text = err.to_string();
    let lower = text.to_lowercase();
    if has_word_adi(&text) || lower.contains("anisette") || lower.contains("provision") {
        return true;
    }
    false
}

/// True when the saved anisette state itself looks broken (worth resetting before the next try),
/// as opposed to a plain network failure.
pub fn needs_state_reset(err: &AppError) -> bool {
    let text = err.to_string();
    let lower = text.to_lowercase();
    // Only clear ADI / invalid-state errors point at corrupt saved state. Anything that
    // merely mentions provisioning is usually a network or server problem, and wiping the
    // state would force a new 2-step code (and destroy imported state).
    has_word_adi(&text) || lower.contains("invalid state")
}

/// Runs `attempt` once per server until one works. Returns the result and the server that
/// worked. Stops at the first error that is not an anisette failure, and never falls back
/// once `past_2fa` is set (Apple already sent a code; a new sign-in would send another).
pub async fn login_with_fallback<T, F, Fut>(
    servers: Vec<String>,
    past_2fa: Arc<AtomicBool>,
    mut attempt: F,
) -> Result<(T, String), AppError>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = Result<T, AppError>>,
{
    let mut last_err = AppError::Anisette("No anisette servers to try".into());
    for server in servers {
        match attempt(server.clone()).await {
            Ok(v) => return Ok((v, server)),
            Err(e) => {
                if past_2fa.load(Ordering::SeqCst) || !is_anisette_failure(&e) {
                    return Err(e);
                }
                tracing::warn!("Anisette server {} failed, trying next", server);
                last_err = e;
            }
        }
    }
    Err(match last_err {
        e @ AppError::Anisette(_) => e,
        other => AppError::Anisette(other.to_string()),
    })
}

pub fn read_last_good(app: &AppHandle) -> Option<String> {
    let store = app.store("data.json").ok()?;
    store
        .get(LAST_GOOD_KEY)
        .and_then(|v| v.as_str().map(str::to_string))
}

pub fn write_last_good(app: &AppHandle, server: &str) {
    if let Ok(store) = app.store("data.json") {
        store.set(LAST_GOOD_KEY, serde_json::Value::String(server.to_string()));
    }
}

#[tauri::command]
pub fn anisette_servers() -> Vec<String> {
    DEFAULT_SERVERS.iter().map(|s| (*s).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use std::cell::Cell;

    #[test]
    fn ordered_servers_custom_only() {
        assert_eq!(
            ordered_servers(Some("ani3.stikstore.app"), Some("x.example")),
            vec!["x.example".to_string()]
        );
    }

    #[test]
    fn ordered_servers_last_good_first() {
        let v = ordered_servers(Some("ani3.stikstore.app"), None);
        assert_eq!(v[0], "ani3.stikstore.app");
        assert_eq!(v.len(), 5);
        let mut d = v.clone();
        d.sort();
        d.dedup();
        assert_eq!(d.len(), 5);
    }

    #[test]
    fn login_tries_each_server_once() {
        let calls = Cell::new(0);
        let res: Result<((), String), AppError> =
            block_on(login_with_fallback(ordered_servers(None, None), Arc::new(AtomicBool::new(false)), |_s| {
                calls.set(calls.get() + 1);
                async { Err(AppError::Anisette("down".into())) }
            }));
        assert_eq!(calls.get(), 5);
        assert!(matches!(res, Err(AppError::Anisette(_))));
    }

    #[test]
    fn login_stops_on_wrong_password() {
        let calls = Cell::new(0);
        let res: Result<(), AppError> = block_on(async {
            login_with_fallback(ordered_servers(None, None), Arc::new(AtomicBool::new(false)), |_s| {
                calls.set(calls.get() + 1);
                async { Err::<(), _>(AppError::Auth("-20101".into())) }
            })
            .await
            .map(|_| ())
        });
        assert_eq!(calls.get(), 1);
        assert!(matches!(res, Err(AppError::Auth(_))));
    }

    #[test]
    fn login_returns_working_server() {
        let calls = Cell::new(0);
        let servers = ordered_servers(None, None);
        let (_, used) = block_on(login_with_fallback(servers.clone(), Arc::new(AtomicBool::new(false)), |_s| {
            calls.set(calls.get() + 1);
            let n = calls.get();
            async move {
                if n < 3 {
                    Err(AppError::Anisette("down".into()))
                } else {
                    Ok(())
                }
            }
        }))
        .unwrap();
        assert_eq!(used, servers[2]);
    }

    #[test]
    fn no_fallback_after_2fa() {
        let calls = Cell::new(0);
        let flag = Arc::new(AtomicBool::new(false));
        let f2 = flag.clone();
        let res: Result<(), AppError> = block_on(async {
            login_with_fallback(ordered_servers(None, None), flag, |_s| {
                calls.set(calls.get() + 1);
                f2.store(true, Ordering::SeqCst);
                async { Err::<(), _>(AppError::Anisette("headers after 2fa".into())) }
            })
            .await
            .map(|_| ())
        });
        assert_eq!(calls.get(), 1);
        assert!(matches!(res, Err(AppError::Anisette(_))));
    }

    #[test]
    fn background_2fa_tries_one_server() {
        // Non-interactive 2FA: the callback sets past_2fa and fails at once. Even if the
        // failure text looks like an anisette problem, the next server must not be tried.
        let calls = Cell::new(0);
        let flag = Arc::new(AtomicBool::new(false));
        let f2 = flag.clone();
        let res: Result<(), AppError> = block_on(async {
            login_with_fallback(ordered_servers(None, None), flag, |_s| {
                calls.set(calls.get() + 1);
                f2.store(true, Ordering::SeqCst);
                async { Err::<(), _>(AppError::Misc("A 2-step code is needed (ADI)".into())) }
            })
            .await
            .map(|_| ())
        });
        assert_eq!(calls.get(), 1);
        assert!(res.is_err());
    }

    #[test]
    fn provisioning_timeout_keeps_state() {
        for msg in [
            "Anisette provisioning timed out",
            "Anisette provisioning failed: x",
            "Failed to provision the device: error sending request",
            "provisioning: connection reset",
        ] {
            assert!(!needs_state_reset(&AppError::Misc(msg.into())), "{msg}");
        }
        assert!(needs_state_reset(&AppError::Misc("ADI error".into())));
        assert!(needs_state_reset(&AppError::Misc("Invalid state in anisette store".into())));
    }

    #[test]
    fn classifies_errors() {
        assert!(is_anisette_failure(&AppError::Misc("ADI provisioning failed".into())));
        assert!(is_anisette_failure(&AppError::Misc(
            "anisette: connection refused".into()
        )));
        assert!(!is_anisette_failure(&AppError::Auth("anisette".into())));
        assert!(!is_anisette_failure(&AppError::Misc("something else".into())));
    }
}
