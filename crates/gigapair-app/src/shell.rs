//! Everything around the window: the one connection to the service, the
//! tray icon, and opening, closing and reopening the window. The app keeps
//! running in the tray when the window closes (unless the user turned that
//! off, or there is no tray), and quits from the tray's menu. Quitting the
//! app never stops the service, so transfers keep going.

use std::collections::HashMap;

use gigapair_core::api::{Event, Request, Response};
use gigapair_core::dirs::AppDirs;
use gigapair_core::lang::{self, Language};
use gigapair_core::types::TransferInfo;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Theme, WindowExt};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, Global, QuitMode, TitlebarOptions, WeakEntity,
    WindowBounds, WindowOptions, px, size,
};
use tokio::sync::mpsc;

use crate::app::GigapairApp;
use crate::backend::{Backend, BackendMsg};
use crate::single::Primary;
use crate::sounds::{Player, Sound};
use crate::strings as s;
use crate::tray::{Tray, TrayAction, TrayView, summarize};

pub struct Shell {
    backend: Backend,
    connected: bool,
    /// Last reason the service could not be reached, to log it once.
    last_disconnect: Option<String>,
    /// The `close_to_tray` setting; on until the service says otherwise.
    close_to_tray: bool,
    /// The `sounds` setting; `None` (silent) until the service answers.
    sounds: Option<bool>,
    player: Player,
    tray: Option<Tray>,
    shown: Option<TrayView>,
    window: Option<(AnyWindowHandle, WeakEntity<GigapairApp>)>,
    /// Unfinished transfers, for the tray's summary.
    transfers: HashMap<String, TransferInfo>,
}

impl Global for Shell {}

impl Shell {
    pub fn has_tray(&self) -> bool {
        self.tray.is_some()
    }
}

/// Sets up the service connection, the tray and, unless `background`, the
/// window.
pub fn start(dirs: AppDirs, single: Primary, background: bool, cx: &mut App) {
    // The app decides when to quit, not the last window closing.
    cx.set_quit_mode(QuitMode::Explicit);

    let (actions, mut action_rx) = mpsc::unbounded_channel::<TrayAction>();
    if let Err(e) = single.listen(actions.clone()) {
        tracing::warn!("single-instance listener: {e}");
    }
    let tray = match Tray::new(actions) {
        Ok(t) => {
            tracing::info!("tray icon ready");
            Some(t)
        }
        Err(e) => {
            tracing::warn!("no tray icon ({e}); closing the window quits the app");
            None
        }
    };
    let (backend, mut backend_rx) = Backend::start(dirs);
    cx.set_global(Shell {
        backend,
        connected: false,
        last_disconnect: None,
        close_to_tray: true,
        sounds: None,
        player: Player::default(),
        tray,
        shown: None,
        window: None,
        transfers: HashMap::new(),
    });
    refresh_tray(cx);

    cx.spawn(async move |cx| {
        while let Some(msg) = backend_rx.recv().await {
            cx.update(|cx| on_backend(msg, cx));
        }
    })
    .detach();

    cx.spawn(async move |cx| {
        while let Some(action) = action_rx.recv().await {
            tracing::debug!(?action, "tray action");
            cx.update(|cx| match action {
                TrayAction::Open => show_window(cx),
                TrayAction::Quit => {
                    tracing::info!("quit from the tray; the service keeps running");
                    cx.quit();
                }
            });
        }
    })
    .detach();

    cx.on_window_closed(|cx, _| {
        if !cx.windows().is_empty() {
            return;
        }
        let shell = cx.global_mut::<Shell>();
        shell.window = None;
        if shell.tray.is_some() && shell.close_to_tray {
            tracing::info!("window closed; staying in the tray");
        } else {
            tracing::info!("window closed; quitting (the service keeps running)");
            cx.quit();
        }
    })
    .detach();

    if !background || !cx.global::<Shell>().has_tray() {
        show_window(cx);
    }
}

/// Brings the window to the front, opening it if it was closed.
pub fn show_window(cx: &mut App) {
    let Some(shell) = cx.try_global::<Shell>() else {
        return;
    };
    let (backend, connected, existing) = (
        shell.backend.clone(),
        shell.connected,
        shell.window.as_ref().map(|(h, _)| *h),
    );
    if let Some(handle) = existing
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        cx.activate(true);
        return;
    }

    let bounds = Bounds::centered(None, size(px(1040.), px(700.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(s::APP_NAME.into()),
            ..Default::default()
        }),
        app_id: Some("dev.gigapair.Gigapair".into()),
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        Theme::sync_system_appearance(Some(window), cx);
        // Close through GPUI. Left to Windows, the window is destroyed before
        // GPUI can clean up: that logs invalid window errors and never
        // unregisters its drag and drop, which keeps the closed window in
        // memory (about 55 MB each time) while the app stays in the tray.
        #[cfg(windows)]
        window.on_window_should_close(cx, |window, _| {
            window.remove_window();
            false
        });
        cx.new(|cx| GigapairApp::new(backend, window, cx))
    });
    match opened {
        Ok((handle, app)) => {
            tracing::info!("window opened");
            cx.global_mut::<Shell>().window = Some((handle, app.downgrade()));
            if connected {
                forward(BackendMsg::Connected, cx);
            }
            cx.activate(true);
        }
        Err(e) => {
            tracing::error!("could not open the window: {e:#}");
            if !cx.global::<Shell>().has_tray() {
                cx.quit();
            }
        }
    }
}

/// Says whether the update to `version` that closed the app was installed.
pub fn report_update(version: &str, cx: &mut App) {
    let installed = version == gigapair_core::update::CURRENT;
    tracing::info!(version, installed, "back from an update");
    let Some((handle, _)) = cx.global::<Shell>().window.clone() else {
        return;
    };
    let _ = handle.update(cx, |_, window, cx| {
        let note = if installed {
            Notification::success(s::updated(version))
        } else {
            Notification::error(s::not_updated(version))
        };
        window.push_notification(note, cx);
    });
}

/// The window changed the `close_to_tray` setting.
pub fn set_close_to_tray(on: bool, cx: &mut App) {
    let shell = cx.global_mut::<Shell>();
    if shell.close_to_tray != on {
        tracing::info!(close_to_tray = on, "close button setting changed");
        shell.close_to_tray = on;
    }
}

/// The `sounds` setting was read or changed.
pub fn set_sounds(on: bool, cx: &mut App) {
    cx.global_mut::<Shell>().sounds = Some(on);
}

/// The `language` setting was read or changed. Returns whether the texts
/// changed.
pub fn set_language(language: Language, cx: &mut App) -> bool {
    let before = lang::current();
    lang::set(language);
    let changed = lang::current() != before;
    if changed {
        tracing::info!(?language, "language changed");
        // Its status line has words in every state, so this redraws it.
        refresh_tray(cx);
        cx.refresh_windows();
    }
    changed
}

fn on_backend(msg: BackendMsg, cx: &mut App) {
    let shell = cx.global_mut::<Shell>();
    match &msg {
        BackendMsg::Connected => {
            tracing::info!("connected to the service");
            shell.connected = true;
            shell.last_disconnect = None;
        }
        BackendMsg::Disconnected(reason) => {
            // Reconnection is retried every 2 s: log each new reason once.
            if shell.connected || shell.last_disconnect.as_ref() != Some(reason) {
                tracing::warn!("not connected to the service: {reason}");
            }
            shell.connected = false;
            shell.last_disconnect = Some(reason.clone());
            shell.transfers.clear();
        }
        BackendMsg::Event(ev) => {
            if **ev == Event::Reset && !crate::backend::resetting_here() {
                // This device's data is being deleted (by the CLI or the
                // window): nothing is left to show, and staying would start
                // a new service.
                tracing::info!("this device's data is being deleted; quitting");
                cx.quit();
                return;
            }
            let before = match &**ev {
                Event::Transfer(t) => shell.transfers.get(&t.id),
                _ => None,
            };
            if shell.sounds == Some(true)
                && let Some(sound) = Sound::for_event(ev, before)
            {
                shell.player.play(sound);
            }
            if let Event::Transfer(t) | Event::IncomingRequest(t) = &**ev {
                if t.status.is_terminal() {
                    shell.transfers.remove(&t.id);
                } else {
                    shell.transfers.insert(t.id.clone(), t.clone());
                }
            }
        }
    }
    if matches!(msg, BackendMsg::Connected) {
        load_state(cx);
    }
    refresh_tray(cx);
    forward(msg, cx);
}

/// Hands a service message to the window, if it is open.
fn forward(msg: BackendMsg, cx: &mut App) {
    let Some((handle, app)) = cx.global::<Shell>().window.clone() else {
        return;
    };
    let Some(app) = app.upgrade() else { return };
    let _ = handle.update(cx, |_, window, cx| {
        app.update(cx, |app, cx| app.on_backend(msg, window, cx));
    });
}

/// After (re)connecting: unfinished transfers and the app's own settings.
fn load_state(cx: &mut App) {
    let backend = cx.global::<Shell>().backend.clone();
    let transfers = backend.call(Request::Transfers);
    let config = backend.call(Request::ConfigGet { key: None });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Response::Transfers(list))) = transfers.await {
            cx.update(|cx| {
                cx.global_mut::<Shell>().transfers =
                    list.into_iter().map(|t| (t.id.clone(), t)).collect();
                refresh_tray(cx);
            });
        }
        if let Ok(Ok(Response::Config(entries))) = config.await {
            let on = |key: &str| {
                entries
                    .iter()
                    .find(|e| e.key == key)
                    .and_then(|e| e.value.as_deref())
                    .is_none_or(|v| v == "true")
            };
            let language = entries
                .iter()
                .find(|e| e.key == "language")
                .and_then(|e| Language::parse(e.value.as_deref().unwrap_or_default()))
                .unwrap_or_default();
            cx.update(|cx| {
                set_close_to_tray(on("close_to_tray"), cx);
                set_sounds(on("sounds"), cx);
                // The window reads the setting itself, to update its fields.
                if cx.global::<Shell>().window.is_none() {
                    set_language(language, cx);
                }
            });
        }
    })
    .detach();
}

fn refresh_tray(cx: &mut App) {
    let shell = cx.global_mut::<Shell>();
    let transfers: Vec<TransferInfo> = shell.transfers.values().cloned().collect();
    let view = summarize(shell.connected, &transfers);
    if shell.shown.as_ref() == Some(&view) {
        return;
    }
    if let Some(tray) = shell.tray.as_mut() {
        tray.set(&view);
    }
    shell.shown = Some(view);
}
