//! Desktop notifications (RF-13): incoming requests, finished and failed
//! transfers. Best effort: headless machines simply have none.

use std::collections::{HashMap, HashSet};

use gigapair_core::api::{Event, Request, Response};
use gigapair_core::dirs::AppDirs;
use gigapair_core::engine::Engine;
use gigapair_core::lang::{self, pick};
use gigapair_core::types::{Direction, TransferStatus, format_bytes};
use tokio::sync::broadcast::error::RecvError;

use crate::strings as s;

pub fn spawn(engine: Engine, dirs: &AppDirs) {
    // The last version the user was told about.
    let told = dirs.data.join("update-told");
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
            lang::set(engine.config().language);
            match ev {
                Event::IncomingRequest(t) => show_with(
                    &engine,
                    &t.id.clone(),
                    pick("Incoming transfer", "Transferencia entrante").into(),
                    move |buttons| s::incoming(&t, buttons),
                    &[Action::Accept, Action::Decline],
                ),
                Event::PairRequest(p) => show(
                    pick("Pairing request", "Solicitud de vinculación"),
                    &s::pairing(&p.remote_name, &p.fingerprint),
                ),
                Event::RelayFirstUse { .. } => show(
                    pick("Transfer via relay", "Transferencia por un relay"),
                    s::relay_notice(),
                ),
                Event::Transfer(t) => {
                    let label = lang::label(&t.label);
                    if t.relay_question.is_none() {
                        asked.remove(&t.id);
                    } else if asked.insert(t.id.clone()) {
                        show(&s::no_direct(&t.peer_name), &s::relay_question(&label));
                    }
                    let prev = last.insert(t.id.clone(), t.status);
                    if prev == Some(t.status) || prev.is_none() && t.status.is_terminal() {
                        continue;
                    }
                    let error = t.error.as_deref().map(lang::message);
                    match t.status {
                        TransferStatus::Completed => {
                            let body = format!("{} · {}", format_bytes(t.total_bytes), t.peer_name);
                            let buttons: &[Action] = match t.direction {
                                Direction::Receive => &[Action::ShowInFolder],
                                Direction::Send => &[],
                            };
                            show_with(
                                &engine,
                                &t.id,
                                s::completed(t.direction, &label),
                                move |_| body,
                                buttons,
                            )
                        }
                        TransferStatus::Failed => show(
                            &s::failed(&label),
                            &error.unwrap_or(pick("Unknown error", "Error desconocido").into()),
                        ),
                        TransferStatus::Rejected if t.direction == Direction::Send => show(
                            &s::declined(&t.peer_name, &label),
                            &error.unwrap_or_default(),
                        ),
                        _ => {}
                    }
                    if t.status.is_terminal() {
                        last.remove(&t.id);
                    }
                }
                Event::UpdateAvailable(release) => {
                    // Once per version, not every day.
                    let version = release.version.as_str();
                    if std::fs::read_to_string(&told).ok().as_deref() != Some(version) {
                        show(&s::update_available(version), s::update_available_text());
                        if let Err(e) = std::fs::write(&told, version) {
                            tracing::debug!("could not write {}: {e}", told.display());
                        }
                    }
                }
                _ => {}
            }
        }
    });
}

/// What a button of a notification does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Accept,
    Decline,
    ShowInFolder,
}

impl Action {
    /// Identifies the button to the system.
    fn id(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Decline => "decline",
            Self::ShowInFolder => "folder",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        [Self::Accept, Self::Decline, Self::ShowInFolder]
            .into_iter()
            .find(|a| a.id() == id)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Accept => pick("Accept", "Aceptar"),
            Self::Decline => pick("Decline", "Rechazar"),
            Self::ShowInFolder => pick("Show in folder", "Mostrar en la carpeta"),
        }
    }
}

/// Does what the user clicked on the notification of transfer `id`.
async fn act(engine: &Engine, action: Action, id: String) {
    tracing::info!(transfer = %id, ?action, "clicked on a notification");
    let request = match action {
        Action::Accept => Request::Accept { id, dest_dir: None },
        Action::Decline => Request::Reject { id },
        Action::ShowInFolder => Request::TransferDetails { id },
    };
    match engine.handle(request).await {
        Response::Details(d) => {
            let _ = tokio::task::spawn_blocking(move || {
                show_in_folder(&d.locations, d.transfer.dest_dir.as_deref())
            })
            .await;
        }
        // For example, it was already answered in the app, or it no longer
        // fits on the disk.
        Response::Error { message } => {
            tracing::info!("the notification's action failed: {message}");
            show(
                pick("That didn't work", "No se pudo hacer"),
                &lang::message(&message),
            );
        }
        _ => {}
    }
}

/// Selects the first location that still exists in the file manager, or
/// opens the folder it was saved in.
fn show_in_folder(locations: &[String], folder: Option<&str>) {
    use std::path::Path;
    // Explorer can't open a `\\?\` path.
    let plain = |p: &str| p.strip_prefix(r"\\?\").unwrap_or(p).to_owned();
    let found = locations
        .iter()
        .map(|p| plain(p))
        .find(|p| Path::new(p).exists());
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        let mut explorer = std::process::Command::new("explorer.exe");
        match (found, folder) {
            // A file name can't contain quotes on Windows.
            (Some(path), _) => explorer.raw_arg(format!("/select,\"{path}\"")),
            (None, Some(folder)) => explorer.arg(plain(folder)),
            (None, None) => return,
        };
        explorer.spawn().map(|_| ())
    };
    #[cfg(not(windows))]
    let result = {
        // No standard way to select a file; its folder will do.
        let parent = found.and_then(|p| Some(Path::new(&p).parent()?.to_owned()));
        let Some(dir) = parent.or_else(|| folder.map(Into::into)) else {
            return;
        };
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(dir)
            .status()
            .map(|_| ())
    };
    if let Err(e) = result {
        tracing::warn!("could not open the file manager: {e}");
    }
}

/// Whether notifications can have buttons here. Not on macOS, nor on Linux
/// desktops that don't offer them (or without a desktop).
fn has_buttons() -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    {
        cfg!(windows)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        notify_rust::get_capabilities().is_ok_and(|c| c.iter().any(|c| c == "actions"))
    }
}

/// A notification without buttons.
fn show(summary: &str, body: &str) {
    let (summary, body) = (summary.to_owned(), body.to_owned());
    // Some backends block (D-Bus round trip); keep them off the runtime.
    std::thread::spawn(move || display(&summary, &body, &[], |_| {}));
}

/// A notification about transfer `id` with `buttons`. `body` is told whether
/// they will be there.
fn show_with(
    engine: &Engine,
    id: &str,
    summary: String,
    body: impl FnOnce(bool) -> String + Send + 'static,
    buttons: &'static [Action],
) {
    let (engine, id) = (engine.clone(), id.to_owned());
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let buttons = if has_buttons() { buttons } else { &[] };
        display(&summary, &body(!buttons.is_empty()), buttons, move |a| {
            let (engine, id) = (engine.clone(), id.clone());
            runtime.spawn(async move { act(&engine, a, id).await });
        });
    });
}

/// Shows a notification. `clicked` may run much later: on Windows, for as
/// long as it stays in the notification center and the service runs.
#[cfg(windows)]
fn display(
    summary: &str,
    body: &str,
    buttons: &[Action],
    clicked: impl Fn(Action) + Send + 'static,
) {
    use tauri_winrt_notification::{Duration, Toast};
    let app_id = if registered() {
        APP_ID
    } else {
        Toast::POWERSHELL_APP_ID
    };
    let mut toast = Toast::new(app_id)
        .title(summary)
        .text1(body)
        // The app has its own sounds.
        .sound(None)
        .duration(if buttons.contains(&Action::Accept) {
            Duration::Long
        } else {
            Duration::Short
        })
        .on_activated(move |id| {
            match id.as_deref().and_then(Action::from_id) {
                Some(action) => clicked(action),
                None => open_app(),
            }
            Ok(())
        });
    for b in buttons {
        toast = toast.add_button(b.label(), b.id());
    }
    if let Err(e) = toast.show() {
        tracing::debug!("notification not shown: {e}");
    }
}

/// Shows a notification and, if it has buttons, waits here until it closes.
#[cfg(not(windows))]
fn display(
    summary: &str,
    body: &str,
    buttons: &[Action],
    clicked: impl Fn(Action) + Send + 'static,
) {
    let mut notification = notify_rust::Notification::new();
    notification.appname("Gigapair").summary(summary).body(body);
    for b in buttons {
        notification.action(b.id(), b.label());
    }
    match notification.show() {
        #[cfg(not(target_os = "macos"))]
        Ok(shown) if !buttons.is_empty() => shown.wait_for_action(|id| {
            if let Some(action) = Action::from_id(id) {
                clicked(action);
            }
        }),
        Ok(_) => {
            // Without buttons nothing can be clicked.
            let _ = clicked;
        }
        Err(e) => tracing::debug!("notification not shown: {e}"),
    }
}

/// Opens the desktop app installed next to the service, or brings its window
/// to the front.
#[cfg(windows)]
fn open_app() {
    let app = std::env::current_exe().map(|p| p.with_file_name("gigapair-app.exe"));
    if let Err(e) = app.and_then(|app| std::process::Command::new(app).spawn()) {
        tracing::warn!("could not open the app: {e}");
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_keep_their_ids() {
        for a in [Action::Accept, Action::Decline, Action::ShowInFolder] {
            assert_eq!(Action::from_id(a.id()), Some(a));
        }
        // What systems send for a click elsewhere, or for closing it.
        assert_eq!(Action::from_id("default"), None);
        assert_eq!(Action::from_id("__closed"), None);
    }
}
