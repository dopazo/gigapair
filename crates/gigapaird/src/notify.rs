//! Desktop notifications (RF-13): incoming requests, finished and failed
//! transfers. Best effort: headless machines simply have none.

use std::collections::{HashMap, HashSet};

use gigapair_core::api::{Event, RELAY_NOTICE};
use gigapair_core::engine::Engine;
use gigapair_core::types::{Direction, TransferStatus, format_bytes};
use tokio::sync::broadcast::error::RecvError;

pub fn spawn(engine: Engine) {
    tokio::spawn(async move {
        let mut events = engine.subscribe();
        let mut asked: HashSet<String> = HashSet::new();
        let mut last: HashMap<String, TransferStatus> = HashMap::new();
        loop {
            let ev = match events.recv().await {
                Ok(ev) => ev,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            };
            if !engine.config().notifications {
                continue;
            }
            match ev {
                Event::IncomingRequest(t) => show(
                    "Incoming transfer",
                    &format!(
                        "{} wants to send you {} ({}). Open Gigapair to accept.",
                        t.peer_name,
                        t.label,
                        format_bytes(t.total_bytes)
                    ),
                ),
                Event::PairRequest(p) => show(
                    "Pairing request",
                    &format!(
                        "{} used your pairing code. Check that both devices show: {}",
                        p.remote_name, p.fingerprint
                    ),
                ),
                Event::RelayFirstUse { .. } => show("Transfer via relay", RELAY_NOTICE),
                Event::Transfer(t) => {
                    if t.relay_question.is_none() {
                        asked.remove(&t.id);
                    } else if asked.insert(t.id.clone()) {
                        show(
                            &format!("No direct connection to {}", t.peer_name),
                            &format!(
                                "{} is waiting. Open Gigapair to check the connection or send it through a relay anyway.",
                                t.label
                            ),
                        );
                    }
                    let prev = last.insert(t.id.clone(), t.status);
                    if prev == Some(t.status) || prev.is_none() && t.status.is_terminal() {
                        continue;
                    }
                    let verb = match t.direction {
                        Direction::Send => "Sent",
                        Direction::Receive => "Received",
                    };
                    match t.status {
                        TransferStatus::Completed => show(
                            &format!("{verb} {}", t.label),
                            &format!("{} · {}", format_bytes(t.total_bytes), t.peer_name),
                        ),
                        TransferStatus::Failed => show(
                            &format!("Transfer failed: {}", t.label),
                            t.error.as_deref().unwrap_or("Unknown error"),
                        ),
                        TransferStatus::Rejected if t.direction == Direction::Send => show(
                            &format!("{} declined {}", t.peer_name, t.label),
                            t.error.as_deref().unwrap_or(""),
                        ),
                        _ => {}
                    }
                    if t.status.is_terminal() {
                        last.remove(&t.id);
                    }
                }
                _ => {}
            }
        }
    });
}

fn show(summary: &str, body: &str) {
    let summary = summary.to_owned();
    let body = body.to_owned();
    // Some backends block (D-Bus round trip); keep them off the runtime.
    std::thread::spawn(move || {
        let mut notification = notify_rust::Notification::new();
        notification
            .appname("Gigapair")
            .summary(&summary)
            .body(&body);
        #[cfg(windows)]
        if registered() {
            notification.app_id(APP_ID);
        }
        let result = notification.show();
        if let Err(e) = result {
            tracing::debug!("notification not shown: {e}");
        }
    });
}

/// The name notifications appear under on Windows. The MSI registers it
/// (`wix/main.wxs`).
#[cfg(windows)]
const APP_ID: &str = "dev.gigapair.Gigapair";

/// Whether the MSI registered [`APP_ID`]. Windows silently drops the
/// notifications of an unknown id, so without it (the PowerShell installer, a
/// development build) they keep appearing as Windows PowerShell's.
#[cfg(windows)]
fn registered() -> bool {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(&format!("Software\\Classes\\AppUserModelId\\{APP_ID}"));
    let value = wide("DisplayName");
    // SAFETY: both strings are NUL-terminated and outlive the call; the null
    // output pointers ask only whether the value exists.
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    rc == ERROR_SUCCESS
}
