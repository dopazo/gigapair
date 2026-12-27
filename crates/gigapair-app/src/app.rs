//! The main window: contacts on the left; on the right, the selected
//! contact's drop zone and the transfer queue, or pairing, history or
//! settings. Everything goes through the service (no business logic here).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gigapair_core::api::{Event, Request, Response, StatusInfo};
use gigapair_core::dirs::AppDirs;
use gigapair_core::lang::{self, Lang, Language};
use gigapair_core::types::{
    ConnInfo, ConnKind, Contact, Direction, PendingPair, TransferDetails, TransferInfo,
    TransferStatus, format_bytes, format_duration, now_secs,
};
use gigapair_core::update::{self, UpdateInfo, UpdateReady};
use gpui_kit::base::input as edit;
use gpui_kit::base::{SelectableText, TextSelection};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme, Disableable, Sizable, Theme, ThemeMode, WindowExt, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    Anchor, AnyElement, AppContext, ClipboardItem, Context, Div, ElementId, Entity, ExternalPaths,
    FontFeatures, FontWeight, Hsla, InteractiveElement, IntoElement, Keystroke, MouseButton,
    ParentElement, PathPromptOptions, Render, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Subscription, Svg, Window, div, px, relative, svg,
};

use crate::backend::{Backend, BackendMsg};
use crate::qr;
use crate::shell;
use crate::strings as s;
use crate::style::{self, Palette};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Page {
    Contact(String),
    AddContact,
    History,
    Settings,
}

pub struct GigapairApp {
    backend: Backend,
    connected: bool,
    last_error: Option<String>,
    status: Option<StatusInfo>,
    contacts: Vec<Contact>,
    transfers: Vec<TransferInfo>,
    history: Vec<TransferInfo>,
    config: HashMap<String, Option<String>>,
    pending_pairs: Vec<PendingPair>,
    page: Page,
    pair_code: Option<(String, i64)>,
    relay_banner: Option<String>,
    /// The version whose "is available" banner was dismissed.
    update_dismissed: Option<String>,
    /// The "What is a relay?" panel in the settings is open.
    relay_info_open: bool,
    /// The same, in the question about sending through a relay.
    relay_help_open: bool,
    remove_armed: bool,
    /// The transfer whose "Cancel" waits for a confirmation.
    cancel_asked: Option<String>,
    /// "Delete this device's data" was clicked once; the next click deletes.
    reset_armed: bool,
    resetting: bool,
    /// The contact page shows the rename field.
    renaming: bool,
    start_at_login: Option<bool>,
    /// Where the service and the app write their log files.
    logs_dir: Option<PathBuf>,
    /// Settings → Check for updates.
    update: UpdateCheck,
    /// "Restart now" was clicked; the service is on its way back.
    restarting: bool,
    settings_tab: SettingsTab,
    /// Add contact shows "I have a code" instead of this device's code.
    have_code: bool,
    /// Why the pasted code didn't work, shown under the field.
    code_error: Option<String>,
    contacts_loaded: bool,
    code_input: Entity<InputState>,
    pair_name_inputs: HashMap<String, Entity<InputState>>,
    rename_input: Entity<InputState>,
    device_input: Entity<InputState>,
    relay_input: Entity<InputState>,
    limit_input: Entity<InputState>,
    /// "Clear history" was clicked once; the next click clears it.
    clear_armed: bool,
    history_search: Entity<InputState>,
    history_dir: Option<Direction>,
    /// Only failed, cancelled or rejected transfers.
    history_problems: bool,
    /// Finished transfers loaded; "Show older" raises it.
    history_limit: u32,
    /// The service may hold older finished transfers than were loaded.
    history_more: bool,
    /// History rows showing their details, with the details once loaded.
    expanded: HashMap<String, Option<TransferDetails>>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Network,
    Advanced,
    About,
}

/// Finished transfers loaded at first, and added by each "Show older".
const HISTORY_PAGE: u32 = 200;

/// Files listed in a history row's details (the service sends more).
const DETAILS_FILES_SHOWN: usize = 20;

type Done = Box<dyn FnOnce(&mut GigapairApp, Response, &mut Window, &mut Context<GigapairApp>)>;

/// Where "Check for updates" stands. Only checked when clicked; the daily
/// check (`auto_check_updates`) is the service's and shows a banner.
enum UpdateCheck {
    NotYet,
    Checking,
    Done(UpdateInfo),
    Downloading(UpdateInfo),
    /// A message ready to show.
    Failed(String),
}

impl GigapairApp {
    /// Service messages arrive through [`Self::on_backend`], called by the
    /// shell, which owns the one connection to the service.
    pub fn new(backend: Backend, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Countdown for the pairing code and coarse refresh of speeds.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        cx.observe_window_appearance(window, |app, window, cx| {
            // Only a "system" choice follows the operating system.
            if !matches!(app.config_str("theme").as_str(), "light" | "dark") {
                Theme::sync_system_appearance(Some(window), cx);
            }
        })
        .detach();

        let input = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };

        let code_input = input(s::CODE_PLACEHOLDER, window, cx);
        let rename_input = input(s::name_placeholder(), window, cx);
        let device_input = input(s::settings_device(), window, cx);
        let relay_input = input("https://relay.example.com", window, cx);
        let limit_input = input(s::no_limit(), window, cx);
        let history_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(s::search_history())
                .clean_on_escape()
        });

        // Enter in a field does what its button does.
        let on_enter = |input: &Entity<InputState>,
                        window: &mut Window,
                        cx: &mut Context<Self>,
                        f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            cx.subscribe_in(input, window, move |app, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    f(app, window, cx)
                }
            })
        };
        let on_commit =
            |input: &Entity<InputState>,
             window: &mut Window,
             cx: &mut Context<Self>,
             f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                cx.subscribe_in(input, window, move |app, _, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } | InputEvent::Blur = ev {
                        f(app, window, cx)
                    }
                })
            };
        let weak = cx.entity().downgrade();
        let subscriptions = vec![
            on_enter(&code_input, window, cx, Self::join_code),
            on_enter(&rename_input, window, cx, Self::save_rename),
            // A setting typed in a field is saved on Enter or on leaving it.
            on_commit(&device_input, window, cx, Self::save_device_name),
            on_commit(&relay_input, window, cx, Self::save_relay),
            on_commit(&limit_input, window, cx, Self::save_limit),
            cx.subscribe_in(&code_input, window, |app, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev
                    && app.code_error.take().is_some()
                {
                    cx.notify()
                }
            }),
            cx.subscribe_in(&history_search, window, |_, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    cx.notify()
                }
            }),
            // Before any element sees the keys, so they work wherever the
            // focus is (an input included).
            cx.intercept_keystrokes(move |event, window, cx| {
                let handled = weak
                    .update(cx, |app, cx| app.on_shortcut(&event.keystroke, window, cx))
                    .unwrap_or(false);
                if handled {
                    cx.stop_propagation();
                }
            }),
        ];

        Self {
            backend,
            connected: false,
            last_error: None,
            status: None,
            contacts: Vec::new(),
            transfers: Vec::new(),
            history: Vec::new(),
            config: HashMap::new(),
            pending_pairs: Vec::new(),
            page: Page::AddContact,
            pair_code: None,
            relay_banner: None,
            update_dismissed: None,
            relay_info_open: false,
            relay_help_open: false,
            remove_armed: false,
            cancel_asked: None,
            reset_armed: false,
            resetting: false,
            renaming: false,
            start_at_login: gigapair_core::service::status().ok().map(|s| s.installed),
            logs_dir: AppDirs::from_env().ok().map(|d| d.logs),
            update: UpdateCheck::NotYet,
            restarting: false,
            settings_tab: SettingsTab::General,
            have_code: false,
            code_error: None,
            contacts_loaded: false,
            code_input,
            pair_name_inputs: HashMap::new(),
            rename_input,
            device_input,
            relay_input,
            limit_input,
            clear_armed: false,
            history_search,
            history_dir: None,
            history_problems: false,
            history_limit: HISTORY_PAGE,
            history_more: false,
            expanded: HashMap::new(),
            _subscriptions: subscriptions,
        }
    }

    // ---------- service plumbing ----------

    fn call(
        &mut self,
        req: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Response, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let rx = self.backend.call(req);
        let done: Done = Box::new(done);
        cx.spawn_in(window, async move |this, cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err(s::connection_lost().into()));
            let _ = this.update_in(cx, |app, window, cx| match result {
                Ok(resp) => done(app, resp, window, cx),
                Err(msg) => app.notify_error(msg, window, cx),
            });
        })
        .detach();
    }

    /// Asks the service to check GitHub for a newer release. The answer
    /// (or the error) is shown under the button, not as a notification.
    fn check_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update = UpdateCheck::Checking;
        cx.notify();
        let rx = self.backend.call(Request::CheckUpdate);
        cx.spawn_in(window, async move |this, cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err(s::connection_lost().into()));
            let _ = this.update(cx, |app, cx| {
                app.update = match result {
                    Ok(Response::Update(info)) => UpdateCheck::Done(info),
                    Ok(other) => UpdateCheck::Failed(s::unexpected_reply(&other)),
                    Err(msg) => {
                        tracing::warn!("update check failed: {msg}");
                        UpdateCheck::Failed(msg)
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Downloads the update, hands it to Windows' installer and quits: the
    /// installer opens the app again.
    fn install_update(&mut self, info: UpdateInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.update = UpdateCheck::Downloading(info);
        cx.notify();
        let rx = self.backend.call(Request::DownloadUpdate);
        cx.spawn_in(window, async move |this, cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err(s::connection_lost().into()));
            let _ = this.update(cx, |app, cx| {
                let started = match result {
                    Ok(Response::UpdateReady(ready)) => run_installer(&ready),
                    Ok(other) => Err(s::unexpected_reply(&other)),
                    Err(msg) => Err(msg),
                };
                match started {
                    Ok(()) => {
                        tracing::info!("quitting to be updated");
                        cx.quit();
                    }
                    Err(msg) => {
                        tracing::warn!("update failed: {msg}");
                        app.update = UpdateCheck::Failed(msg);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Fire-and-forget request; errors are shown.
    fn act(&mut self, req: Request, window: &mut Window, cx: &mut Context<Self>) {
        self.call(req, window, cx, |_, _, _, _| {});
    }

    fn notify_error(&mut self, msg: String, window: &mut Window, cx: &mut Context<Self>) {
        tracing::warn!("shown to the user: {msg}");
        window.push_notification(Notification::error(lang::message(&msg).into_owned()), cx);
        cx.notify();
    }

    fn refresh_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_status(window, cx);
        self.load_contacts(window, cx);
        self.call(Request::Transfers, window, cx, |app, r, _, cx| {
            if let Response::Transfers(list) = r {
                app.transfers = list;
                cx.notify();
            }
        });
        self.load_history(window, cx);
        self.load_config(window, cx);
        self.call(Request::PendingPairs, window, cx, |app, r, window, cx| {
            if let Response::PendingPairs(list) = r {
                for p in &list {
                    app.ensure_name_input(p, window, cx);
                }
                if list.iter().any(|p| p.incoming) {
                    app.page = Page::AddContact;
                }
                app.pending_pairs = list;
                cx.notify();
            }
        });
    }

    fn load_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.call(Request::Status, window, cx, |app, r, window, cx| {
            if let Response::Status(st) = r {
                if app.status.is_none() {
                    app.device_input
                        .update(cx, |i, cx| i.set_value(st.device_name.clone(), window, cx));
                }
                app.status = Some(st);
                cx.notify();
            }
        });
    }

    fn load_contacts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.call(Request::Contacts, window, cx, |app, r, window, cx| {
            if let Response::Contacts(list) = r {
                if let Page::Contact(id) = &app.page
                    && !list.iter().any(|c| &c.node_id == id)
                {
                    app.page = match list.first() {
                        Some(c) => Page::Contact(c.node_id.clone()),
                        None => Page::AddContact,
                    };
                }
                // Start on the first contact. Later the page is the user's
                // choice: contacts coming and going must not change it.
                if !app.contacts_loaded
                    && app.page == Page::AddContact
                    && app.pending_pairs.is_empty()
                    && let Some(first) = list.first()
                {
                    app.page = Page::Contact(first.node_id.clone());
                }
                app.contacts_loaded = true;
                app.contacts = list;
                app.ensure_pair_code(window, cx);
                cx.notify();
            }
        });
    }

    fn load_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.call(
            Request::History {
                limit: self.history_limit,
            },
            window,
            cx,
            |app, r, _, cx| {
                if let Response::Transfers(list) = r {
                    app.history_more = list.len() as u32 >= app.history_limit;
                    app.history = list;
                    cx.notify();
                }
            },
        );
    }

    fn load_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.call(
            Request::ConfigGet { key: None },
            window,
            cx,
            |app, r, window, cx| {
                if let Response::Config(entries) = r {
                    app.config = entries.into_iter().map(|e| (e.key, e.value)).collect();
                    let close_to_tray = app.config_bool("close_to_tray");
                    shell::set_close_to_tray(close_to_tray, cx);
                    shell::set_sounds(app.config_bool("sounds"), cx);
                    apply_theme(&app.config_str("theme"), window, cx);
                    let language = Language::parse(&app.config_str("language"));
                    app.set_language(language.unwrap_or_default(), window, cx);
                    let relay = app.config_str("relay_url");
                    let limit = app.config_str("upload_limit_kib");
                    app.relay_input
                        .update(cx, |i, cx| i.set_value(relay, window, cx));
                    app.limit_input
                        .update(cx, |i, cx| i.set_value(limit_from_kib(&limit), window, cx));
                    cx.notify();
                }
            },
        );
    }

    /// Shows the app in `language`: the texts are read at each render, but the
    /// tray and the fields' placeholders keep theirs until told.
    fn set_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        if !shell::set_language(language, cx) {
            return;
        }
        let mut fields: Vec<_> = std::iter::once(&self.rename_input)
            .chain(self.pair_name_inputs.values())
            .map(|i| (i.clone(), s::name_placeholder()))
            .collect();
        fields.push((self.device_input.clone(), s::settings_device()));
        fields.push((self.limit_input.clone(), s::no_limit()));
        fields.push((self.history_search.clone(), s::search_history()));
        for (input, placeholder) in fields {
            input.update(cx, |i, cx| i.set_placeholder(placeholder, window, cx));
        }
    }

    fn config_bool(&self, key: &str) -> bool {
        self.config
            .get(key)
            .and_then(|v| v.as_deref())
            .is_some_and(|v| v == "true")
    }

    /// The Cubic/BBR choice for the setting `key`.
    fn congestion_choice(
        &self,
        id: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = Palette::get(cx);
        let current = self.config_str(key);
        segmented(&p).children(
            [
                (0usize, s::CONGESTION_CUBIC, "cubic"),
                (1, s::CONGESTION_BBR, "bbr"),
            ]
            .map(|(i, text, value)| {
                segment((id, i), text, current == value, &p, cx).on_click(cx.listener(
                    move |app, _, window, cx| app.set_config(key, value.to_owned(), window, cx),
                ))
            }),
        )
    }

    fn config_str(&self, key: &str) -> String {
        self.config
            .get(key)
            .and_then(|v| v.clone())
            .unwrap_or_default()
    }

    fn set_config(
        &mut self,
        key: &str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.call(
            Request::ConfigSet {
                key: key.to_owned(),
                value,
            },
            window,
            cx,
            |app, _, window, cx| {
                app.load_config(window, cx);
                app.load_status(window, cx);
            },
        );
    }

    pub fn on_backend(&mut self, msg: BackendMsg, window: &mut Window, cx: &mut Context<Self>) {
        match msg {
            BackendMsg::Connected => {
                self.connected = true;
                self.restarting = false;
                self.last_error = None;
                self.refresh_all(window, cx);
            }
            BackendMsg::Disconnected(e) => {
                self.connected = false;
                self.last_error = Some(e);
            }
            BackendMsg::Event(ev) => self.on_event(*ev, window, cx),
        }
        cx.notify();
    }

    fn on_event(&mut self, ev: Event, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            Event::Transfer(t) => self.upsert_transfer(t),
            Event::IncomingRequest(t) => {
                window.push_notification(
                    Notification::info(s::incoming_request(
                        &t.peer_name,
                        &lang::label(&t.label),
                        t.total_bytes,
                    )),
                    cx,
                );
                self.upsert_transfer(t);
            }
            Event::PairRequest(p) => {
                window.push_notification(Notification::info(s::pair_request(&p.remote_name)), cx);
                self.ensure_name_input(&p, window, cx);
                self.pending_pairs.retain(|x| x.id != p.id);
                self.pending_pairs.push(p);
                self.page = Page::AddContact;
            }
            Event::PairCompleted(c) => {
                window.push_notification(Notification::success(s::paired(&c.name)), cx);
                self.pending_pairs.retain(|p| p.node_id != c.node_id);
                self.pair_code = None;
                self.page = Page::Contact(c.node_id.clone());
                self.load_contacts(window, cx);
            }
            Event::ContactsChanged => self.load_contacts(window, cx),
            Event::RelayFirstUse { relay } => {
                self.relay_banner = Some(relay);
            }
            Event::KeepAwake { .. } => self.load_status(window, cx),
            // The status says which one: see the banner in `render`.
            Event::UpdateAvailable(_) => self.load_status(window, cx),
            Event::Notice { message } => {
                window.push_notification(
                    Notification::info(lang::message(&message).into_owned()),
                    cx,
                );
            }
            // The shell quits the app.
            Event::Reset => {}
        }
        cx.notify();
    }

    fn upsert_transfer(&mut self, t: TransferInfo) {
        if t.status.is_terminal() {
            self.transfers.retain(|x| x.id != t.id);
            self.history.retain(|x| x.id != t.id);
            self.history.insert(0, t);
        } else if let Some(x) = self.transfers.iter_mut().find(|x| x.id == t.id) {
            *x = t;
        } else {
            self.transfers.push(t);
        }
    }

    fn ensure_name_input(&mut self, p: &PendingPair, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pair_name_inputs.contains_key(&p.id) {
            let name = p.remote_name.clone();
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(s::name_placeholder())
                    .default_value(name)
            });
            let id = p.id.clone();
            let sub = cx.subscribe_in(
                &input,
                window,
                move |app, _, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        app.confirm_pair(id.clone(), window, cx)
                    }
                },
            );
            self._subscriptions.push(sub);
            self.pair_name_inputs.insert(p.id.clone(), input);
        }
    }

    // ---------- actions ----------

    fn send_paths(
        &mut self,
        contact: String,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let paths = paths.iter().map(|p| p.display().to_string()).collect();
        self.call(
            Request::Send { contact, paths },
            window,
            cx,
            |app, r, window, cx| {
                if let Response::Sent { transfer, warnings } = r {
                    if !warnings.is_empty() {
                        window.push_notification(
                            Notification::warning(s::sent_warnings(warnings.len())),
                            cx,
                        );
                    }
                    app.upsert_transfer(transfer);
                    cx.notify();
                }
            },
        );
    }

    fn pick_and_send(
        &mut self,
        contact: String,
        directories: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |app, window, cx| {
                    app.send_paths(contact, paths, window, cx)
                });
            }
        })
        .detach();
    }

    fn accept_to(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await
                && let Some(dir) = paths.pop()
            {
                let _ = this.update_in(cx, |app, window, cx| {
                    app.act(
                        Request::Accept {
                            id,
                            dest_dir: Some(dir.display().to_string()),
                        },
                        window,
                        cx,
                    )
                });
            }
        })
        .detach();
    }

    /// Switches page, dropping any half-done "click again" or rename.
    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.disarm();
        self.renaming = false;
        cx.notify();
    }

    /// Drops every question waiting for a second click. Returns whether
    /// there was one.
    fn disarm(&mut self) -> bool {
        let was = self.remove_armed
            || self.reset_armed
            || self.clear_armed
            || self.cancel_asked.is_some();
        self.remove_armed = false;
        self.reset_armed = false;
        self.clear_armed = false;
        self.cancel_asked = None;
        was
    }

    /// Reads the settings again: the CLI may have changed them.
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Settings, cx);
        self.load_config(window, cx);
        self.load_status(window, cx);
    }

    fn open_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::AddContact, cx);
        self.ensure_pair_code(window, cx);
    }

    /// Has a code ready when the page that shows it opens. One that expires
    /// while on screen isn't replaced on its own, so a forgotten window
    /// doesn't keep this device open to pairing.
    fn ensure_pair_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let valid = self
            .pair_code
            .as_ref()
            .is_some_and(|(_, expires_at)| *expires_at > now_secs());
        if self.page == Page::AddContact
            && !self.have_code
            && self.pending_pairs.is_empty()
            && !valid
        {
            self.create_code(window, cx);
        }
    }

    fn create_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.call(Request::PairCreate, window, cx, |app, r, _, cx| {
            if let Response::PairCode { code, expires_at } = r {
                app.pair_code = Some((code, expires_at));
                cx.notify();
            }
        })
    }

    /// Restarts the service so it reads its settings again. The connection
    /// to it (`backend`) starts it when it finds it gone.
    fn restart_service(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!("restarting the service to apply settings");
        self.restarting = true;
        self.act(Request::Shutdown, window, cx);
        cx.notify();
    }

    /// The window's keyboard shortcuts (listed by `s::shortcuts`). Returns
    /// whether the key was used.
    fn on_shortcut(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        if k.key == "escape" && !m.modified() {
            if self.renaming {
                self.renaming = false;
                cx.notify();
                return true;
            }
            if self.disarm() {
                cx.notify();
                return true;
            }
            return false;
        }
        if !m.secondary(cx) || m.alt {
            return false;
        }
        let digit = k.key.len() == 1 && ("1"..="9").contains(&k.key.as_str());
        let leaves = digit || matches!(k.key.as_str(), "n" | "f");
        if self.page == Page::Settings && leaves && !m.shift {
            // Saves the field being typed in before the page changes.
            window.blur(cx);
        }
        let contact = match &self.page {
            Page::Contact(id) => Some(id.clone()),
            _ => None,
        };
        match (k.key.as_str(), m.shift) {
            ("o", shift) => {
                let Some(id) = contact else { return false };
                self.pick_and_send(id, shift, window, cx);
            }
            ("n", false) => self.open_pairing(window, cx),
            (",", false) => self.open_settings(window, cx),
            ("f", false) => {
                self.go(Page::History, cx);
                self.history_search.update(cx, |i, cx| i.focus(window, cx));
            }
            (d, false) if d.len() == 1 && ("1"..="9").contains(&d) => {
                let n = d.parse::<usize>().unwrap_or(1) - 1;
                let Some(c) = self.contacts.get(n) else {
                    return false;
                };
                let page = Page::Contact(c.node_id.clone());
                self.go(page, cx);
            }
            _ => return false,
        }
        true
    }

    /// "Connect" on the Add contact page (or Enter in the code field). A
    /// problem is shown under the field, where the user is looking.
    fn join_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.code_input.read(cx).value().to_string();
        if code.trim().is_empty() {
            return;
        }
        self.code_error = None;
        let rx = self.backend.call(Request::PairJoin { code });
        cx.spawn_in(window, async move |this, cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err(s::connection_lost().into()));
            let _ = this.update_in(cx, |app, window, cx| {
                match result {
                    Ok(Response::PendingPair(p)) => {
                        app.ensure_name_input(&p, window, cx);
                        app.pending_pairs.retain(|x| x.id != p.id);
                        app.pending_pairs.push(p);
                        app.code_input
                            .update(cx, |i, cx| i.set_value("", window, cx));
                    }
                    Ok(other) => app.code_error = Some(s::sentence(&s::unexpected_reply(&other))),
                    Err(msg) => {
                        tracing::warn!("pairing failed: {msg}");
                        app.code_error = Some(s::sentence(&lang::message(&msg)));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Words match, pair" (or Enter in the name field).
    fn confirm_pair(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .pair_name_inputs
            .get(&id)
            .map(|i| i.read(cx).value().to_string())
            .unwrap_or_default();
        self.call(
            Request::PairConfirm {
                id: id.clone(),
                name,
            },
            window,
            cx,
            move |app, r, window, cx| {
                app.pending_pairs.retain(|p| p.id != id);
                if let Response::Contact(c) = r {
                    app.pair_code = None;
                    app.page = Page::Contact(c.node_id);
                    app.load_contacts(window, cx);
                }
                cx.notify();
            },
        );
    }

    /// Saves the open contact's new name (button or Enter).
    fn save_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Contact(id) = self.page.clone() else {
            return;
        };
        let name = self.rename_input.read(cx).value().trim().to_string();
        self.renaming = false;
        cx.notify();
        if name.is_empty() {
            return;
        }
        self.call(
            Request::ContactRename {
                contact: id,
                name: name.clone(),
            },
            window,
            cx,
            move |_, _, window, cx| {
                window.push_notification(Notification::success(s::renamed(&name)), cx)
            },
        );
    }

    fn save_device_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.device_input.read(cx).value().trim().to_string();
        let current = self.status.as_ref().map(|st| st.device_name.clone());
        if current.is_some_and(|c| c != value) {
            self.save_setting("device_name", value, window, cx);
        }
    }

    fn save_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.relay_input.read(cx).value().trim().to_string();
        if value != self.config_str("relay_url") {
            self.save_setting("relay_url", value, window, cx);
        }
    }

    fn save_limit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.limit_input.read(cx).value().trim().to_string();
        let current = self.config_str("upload_limit_kib");
        if typed == limit_from_kib(&current) {
            return;
        }
        match limit_to_kib(&typed) {
            Some(kib) => self.save_setting("upload_limit_kib", kib, window, cx),
            None => {
                self.limit_input.update(cx, |i, cx| {
                    i.set_value(limit_from_kib(&current), window, cx)
                });
                self.notify_error(s::bad_limit().into(), window, cx);
            }
        }
    }

    /// Saves a setting typed in a field and says so.
    fn save_setting(
        &mut self,
        key: &'static str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.call(
            Request::ConfigSet {
                key: key.to_owned(),
                value,
            },
            window,
            cx,
            |app, _, window, cx| {
                window.push_notification(Notification::success(s::saved()), cx);
                app.load_config(window, cx);
                app.load_status(window, cx);
            },
        );
    }

    /// The finished transfers that pass the history's search and filters.
    fn filtered_history(&self, cx: &Context<Self>) -> Vec<TransferInfo> {
        let query = self.history_search.read(cx).value().trim().to_lowercase();
        self.history
            .iter()
            .filter(|t| self.history_dir.is_none_or(|d| t.direction == d))
            .filter(|t| !self.history_problems || t.status != TransferStatus::Completed)
            .filter(|t| {
                query.is_empty()
                    || t.label.to_lowercase().contains(&query)
                    || t.peer_name.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history_dir = None;
        self.history_problems = false;
        self.history_search
            .update(cx, |i, cx| i.set_value("", window, cx));
        cx.notify();
    }

    /// Opens or closes a history row's details, loading them the first
    /// time.
    fn toggle_details(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.expanded.remove(&id).is_some() {
            cx.notify();
            return;
        }
        self.expanded.insert(id.clone(), None);
        cx.notify();
        let rx = self
            .backend
            .call(Request::TransferDetails { id: id.clone() });
        cx.spawn_in(window, async move |this, cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err(s::connection_lost().into()));
            let _ = this.update_in(cx, |app, window, cx| {
                match result {
                    Ok(Response::Details(d)) => {
                        if let Some(slot) = app.expanded.get_mut(&id) {
                            *slot = Some(d);
                        }
                    }
                    // Closed again rather than stuck on "Loading…".
                    other => {
                        app.expanded.remove(&id);
                        let msg = match other {
                            Err(msg) => msg,
                            Ok(r) => s::unexpected_reply(&r),
                        };
                        app.notify_error(msg, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_from_history(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.call(
            Request::HistoryRemove { id: id.clone() },
            window,
            cx,
            move |app, _, window, cx| {
                app.history.retain(|t| t.id != id);
                app.expanded.remove(&id);
                window.push_notification(Notification::success(s::removed_from_history()), cx);
                cx.notify();
            },
        );
    }

    /// Shows the transfer's files in the system file manager, selected:
    /// what was received, or what was sent from.
    fn show_in_folder(&mut self, t: &TransferInfo, window: &mut Window, cx: &mut Context<Self>) {
        let fallback = t
            .dest_dir
            .clone()
            .filter(|_| t.direction == Direction::Receive);
        if let Some(Some(d)) = self.expanded.get(&t.id) {
            let locations = d.locations.clone();
            reveal(&locations, fallback.as_deref(), window, cx);
            return;
        }
        self.call(
            Request::TransferDetails { id: t.id.clone() },
            window,
            cx,
            move |_, r, window, cx| {
                if let Response::Details(d) = r {
                    reveal(&d.locations, fallback.as_deref(), window, cx);
                }
            },
        );
    }

    fn choose_download_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await
                && let Some(dir) = paths.pop()
            {
                let _ = this.update_in(cx, |app, window, cx| {
                    app.set_config("download_dir", dir.display().to_string(), window, cx)
                });
            }
        })
        .detach();
    }

    fn toggle_start_at_login(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let result = if on {
            match gigapair_core::ipc::sibling_exe("gigapaird") {
                Some(exe) => AppDirs::from_env()
                    .map_err(|e| e.to_string())
                    .and_then(|d| {
                        gigapair_core::service::install(&exe, &d.logs).map_err(|e| e.to_string())
                    }),
                None => Err(s::no_service_program().into()),
            }
        } else {
            gigapair_core::service::uninstall().map_err(|e| e.to_string())
        };
        match result {
            Ok(_) => self.start_at_login = Some(on),
            Err(e) => self.notify_error(e, window, cx),
        }
        cx.notify();
    }

    // ---------- rendering ----------
    //
    // Three zones, three forms: a dashed target you drop onto, an inverted
    // band that asks you something, and ruled rows you only watch. Signal
    // yellow marks verified data and the primary action, nothing else.

    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let mut col = v_flex()
            .w(px(210.))
            .h_full()
            .flex_shrink_0()
            .px(px(8.))
            .py(px(12.))
            .gap(px(1.))
            .border_r_1()
            .border_color(p.line)
            .child(
                h_flex()
                    .gap(px(8.))
                    .px(px(6.))
                    .pt(px(2.))
                    .pb(px(12.))
                    .child(mark(28., &p))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .font_family(style::FONT_WIDE)
                                    .text_size(px(13.))
                                    .line_height(px(16.))
                                    .child(text(s::APP_NAME)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.ink_3)
                                    .truncate()
                                    .child(
                                        self.status
                                            .as_ref()
                                            .map(|st| st.device_name.clone())
                                            .unwrap_or_default(),
                                    ),
                            ),
                    ),
            )
            .child(small_label(s::contacts(), &p).mx(px(6.)).my(px(4.)));

        if self.contacts.is_empty() {
            col = col.child(
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(p.ink_3)
                    .child(text(s::no_contacts())),
            );
        }
        for c in &self.contacts {
            let selected = self.page == Page::Contact(c.node_id.clone());
            let id = c.node_id.clone();
            let drop_id = c.node_id.clone();
            let (line, percent) = self.contact_line(c);
            let pending = self
                .transfers
                .iter()
                .filter(|t| {
                    t.peer_id == c.node_id
                        && (t.status == TransferStatus::PendingAccept || t.relay_question.is_some())
                })
                .count();
            col = col.child(
                nav_row(
                    SharedString::from(format!("contact-{}", c.node_id)),
                    selected,
                    &p,
                )
                .on_click(cx.listener(move |app, _, _, cx| app.go(Page::Contact(id.clone()), cx)))
                // Files dropped on a contact go to that contact.
                .drag_over::<ExternalPaths>(|style, _, _, cx| {
                    let p = Palette::get(cx);
                    style.bg(p.signal.opacity(0.18)).border_color(p.ink)
                })
                .on_drop(cx.listener(move |app, paths: &ExternalPaths, window, cx| {
                    app.go(Page::Contact(drop_id.clone()), cx);
                    app.send_paths(drop_id.clone(), paths.paths().to_vec(), window, cx)
                }))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(8.))
                        .items_start()
                        .child(online_dot(c.online, &p).mt(px(5.)))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(c.name.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(p.ink_3)
                                        .font_features(tabular())
                                        .child(line),
                                )
                                .children(percent.map(|(percent, live)| {
                                    div()
                                        .mt(px(3.))
                                        .h(px(3.))
                                        .w_full()
                                        .rounded(px(1.5))
                                        .bg(p.cell_empty)
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded(px(1.5))
                                                .w(relative((percent / 100.) as f32))
                                                .bg(if live {
                                                    p.signal
                                                } else {
                                                    p.signal.opacity(0.45)
                                                }),
                                        )
                                })),
                        ),
                )
                .when(pending > 0, |d| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .min_w(px(18.))
                            .h(px(18.))
                            .px(px(5.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.signal)
                            .text_color(p.signal_ink)
                            .text_size(px(11.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(pending.to_string()),
                    )
                }),
            );
        }

        let nav = |id: &'static str,
                   icon: &'static str,
                   label: &'static str,
                   page: Page,
                   app: &Self,
                   cx: &mut Context<Self>| {
            // A button, so it takes keyboard focus like the rest.
            let active = app.page == page;
            let color = if active { p.ink } else { p.ink_2 };
            Button::new(id)
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(8.))
                        .child(glyph(icon, 14., color))
                        .child(label),
                )
                .w_full()
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(if active {
                            p.surface
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .foreground(color)
                        .hover(p.surface)
                        .active(p.surface)
                        .shadow(false),
                )
                .when(active, |b| b.border_1().border_color(p.line))
                .on_click(cx.listener(move |app, _, window, cx| match page {
                    Page::AddContact => app.open_pairing(window, cx),
                    Page::Settings => app.open_settings(window, cx),
                    _ => app.go(page.clone(), cx),
                }))
        };

        col = col
            .child(nav(
                "nav-add",
                style::icon::NAV_ADD,
                s::add_contact(),
                Page::AddContact,
                self,
                cx,
            ))
            .child(div().flex_1())
            .child(nav(
                "nav-history",
                style::icon::NAV_HISTORY,
                s::history(),
                Page::History,
                self,
                cx,
            ))
            .child(nav(
                "nav-settings",
                style::icon::NAV_SETTINGS,
                s::settings(),
                Page::Settings,
                self,
                cx,
            ));
        if self.status.as_ref().is_some_and(|st| st.keeping_awake) {
            col = col.child(
                h_flex()
                    .gap(px(6.))
                    .mt(px(6.))
                    .pt(px(8.))
                    .px(px(6.))
                    .border_t_1()
                    .border_color(p.line)
                    .text_size(px(12.))
                    .text_color(p.ink_2)
                    .child(glyph(style::icon::AWAKE, 13., p.ink_2))
                    .child(text(s::keeping_awake())),
            );
        }
        col
    }

    /// What a contact is up to, for the sidebar: its transfer, or whether
    /// it's online; and the progress (percent, moving now) if there is one.
    fn contact_line(&self, c: &Contact) -> (String, Option<(f64, bool)>) {
        let list: Vec<&TransferInfo> = self
            .transfers
            .iter()
            .filter(|t| t.peer_id == c.node_id)
            .filter(|t| {
                matches!(
                    t.status,
                    TransferStatus::Transferring | TransferStatus::Paused | TransferStatus::Queued
                )
            })
            .collect();
        if list.iter().any(|t| t.relay_question.is_some()) {
            return (s::not_direct_short().to_owned(), None);
        }
        let idle = if c.online { s::online() } else { s::offline() };
        // One moving right now says more than one that waits.
        let Some(first) = list
            .iter()
            .find(|t| t.status == TransferStatus::Transferring)
            .or(list.first())
        else {
            return (idle.to_owned(), None);
        };
        let total: u64 = list.iter().map(|t| t.total_bytes).sum();
        let done: u64 = list.iter().map(|t| t.done_bytes.min(t.total_bytes)).sum();
        let percent = if total == 0 {
            0.
        } else {
            done as f64 * 100. / total as f64
        };
        let live = first.status == TransferStatus::Transferring;
        let line = match (first.status, first.eta_secs) {
            (TransferStatus::Transferring, Some(eta)) if list.len() == 1 => {
                s::moving_line(first.direction, &s::time_left(&format_duration(eta)))
            }
            (TransferStatus::Transferring, _) => {
                s::moving_line(first.direction, &format!("{}%", percent.floor()))
            }
            (status, _) if c.online => format!("{}, {}%", s::status(status), percent.floor()),
            _ => format!("{idle}, {}%", percent.floor()),
        };
        (line, Some((percent, live)))
    }

    /// Pause (or resume) and cancel. Cancelling asks first when it throws
    /// away data that already arrived.
    fn transfer_actions(&self, t: &TransferInfo, cx: &mut Context<Self>) -> Div {
        let id = t.id.clone();
        let (a, b) = (id.clone(), id.clone());
        let paused = t.status == TransferStatus::Paused;
        let loses_data = loses_data(t);
        h_flex()
            .flex_shrink_0()
            .gap(px(4.))
            .child(
                Button::new(SharedString::from(format!("pause-{id}")))
                    .label(if paused { s::resume() } else { s::pause() })
                    .on_click(cx.listener(move |app, _, window, cx| {
                        let req = if paused {
                            Request::Resume { id: a.clone() }
                        } else {
                            Request::Pause { id: a.clone() }
                        };
                        app.act(req, window, cx)
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("cancel-{id}")))
                    .label(s::cancel())
                    .ghost()
                    .on_click(cx.listener(move |app, _, window, cx| {
                        if loses_data {
                            app.cancel_asked = Some(b.clone());
                            cx.notify();
                        } else {
                            app.act(Request::Cancel { id: b.clone() }, window, cx)
                        }
                    })),
            )
    }

    /// The one thing to do with a finished transfer: get it moving again if
    /// it didn't arrive, or see it.
    fn history_action(&self, t: &TransferInfo, cx: &mut Context<Self>) -> Option<Button> {
        let id = t.id.clone();
        let retry = match t.direction {
            Direction::Send if t.status != TransferStatus::Completed => Some(s::send_again()),
            Direction::Receive if t.status == TransferStatus::Failed => Some(s::retry()),
            _ => None,
        };
        if let Some(label) = retry {
            return Some(
                Button::new(SharedString::from(format!("retry-{id}")))
                    .label(label)
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.act(Request::Retry { id: id.clone() }, window, cx)
                    })),
            );
        }
        if t.status != TransferStatus::Completed {
            return None;
        }
        let shown = t.clone();
        Some(
            Button::new(SharedString::from(format!("show-{id}")))
                .label(s::show_in_folder())
                .on_click(
                    cx.listener(move |app, _, window, cx| app.show_in_folder(&shown, window, cx)),
                ),
        )
    }

    /// One unfinished transfer: name and connection, the last minute's
    /// speed, the strip of verified blocks, and the figures.
    fn render_transfer(&self, t: &TransferInfo, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::get(cx);
        let status = t.status;
        let waiting = status == TransferStatus::WaitingAccept;
        let moving = status == TransferStatus::Transferring;
        let mode = match status {
            TransferStatus::Transferring => Some(StripMode::Live),
            TransferStatus::Paused | TransferStatus::Queued => Some(StripMode::Still),
            TransferStatus::Preparing | TransferStatus::Verifying => Some(StripMode::Hashing),
            _ => None,
        };
        let id = t.id.as_str();
        let per_second = |n: u64| format!("{}/s", format_bytes(n));

        let head = h_flex()
            .gap(px(12.))
            .items_start()
            .child(dir_glyph(t.direction, 18., p.ink, &p).mt(px(1.)))
            .child(wrapping_row(
                v_flex()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if waiting { p.ink_2 } else { p.ink })
                            .child(selectable(
                                format!("label-{id}"),
                                lang::label(&t.label).into_owned(),
                            )),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .min_w_0()
                            .flex_wrap()
                            .text_size(px(12.))
                            .text_color(p.ink_2)
                            .child(div().flex_shrink_0().child(s::files(t.file_count)))
                            .children(t.conn.as_ref().map(|c| conn_tag(id, c, &p))),
                    ),
                [self.transfer_actions(t, cx)],
            ));

        // The headline: time left while moving, otherwise what it waits for.
        let headline = match t.eta_secs.filter(|_| moving) {
            _ if t.relay_question.is_some() => s::not_sending().to_owned(),
            Some(eta) => s::time_left(&format_duration(eta)),
            None if moving && t.speed_bps == 0 && !t.speed_samples.is_empty() => {
                s::no_data().to_owned()
            }
            None if moving => s::estimating().to_owned(),
            None => s::status(status).to_owned(),
        };
        let mut figures = h_flex()
            .flex_wrap()
            .items_end()
            .gap_x(px(24.))
            .gap_y(px(8.))
            .child(
                div()
                    .min_w(px(150.))
                    .font_family(style::FONT_WIDE)
                    .text_size(px(17.))
                    .line_height(px(22.))
                    .font_features(tabular())
                    .child(selectable(format!("headline-{id}"), headline)),
            );
        if moving {
            figures = figures.child(figure(
                format!("now-{id}"),
                s::speed_now(),
                per_second(t.speed_bps),
                &p,
            ));
        }
        if status != TransferStatus::Preparing
            && let Some(st) = &t.stats
        {
            figures = figures
                .child(figure(
                    format!("avg-{id}"),
                    s::speed_average(),
                    per_second(st.avg_bps),
                    &p,
                ))
                .child(figure(
                    format!("peak-{id}"),
                    s::speed_peak(),
                    per_second(st.peak_bps),
                    &p,
                ));
        }
        let (label, value) = if mode.is_some() && status != TransferStatus::Preparing {
            let (done, of) = amount_parts(Some(t.done_bytes), t.total_bytes);
            (
                match t.direction {
                    Direction::Send => s::amount_sent(),
                    Direction::Receive => s::amount_received(),
                },
                format!("{done} {of}, {}%", t.percent().floor()),
            )
        } else if mode.is_some() {
            (s::checked(), format!("{}%", t.percent().floor()))
        } else {
            (s::size(), format_bytes(t.total_bytes))
        };
        figures =
            figures
                .child(div().flex_1())
                .child(figure(format!("done-{id}"), label, value, &p));

        let hint = t
            .conn
            .as_ref()
            .filter(|c| c.kind == ConnKind::Relay && t.relay_question.is_none())
            .map(|c| s::relay_in_use(&t.peer_name, c.same_network));
        let line = |key: &str, color: Hsla, content: String| {
            div()
                .text_size(px(12.))
                .text_color(color)
                .child(selectable(format!("{key}-{id}"), content))
        };

        v_flex()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(8.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .child(head)
            .when_some(t.relay_question.as_ref(), |d, c| {
                d.child(self.render_relay_question(t, c, cx))
            })
            .when(moving && t.speed_samples.len() > 1, |d| {
                d.child(speed_graph(&t.speed_samples, &p))
            })
            .when_some(mode, |d, mode| d.child(strip(t.percent(), mode, &p)))
            .child(figures)
            .when_some(hint, |d, hint| d.child(line("hint", p.ink_2, hint)))
            .when_some(t.note.as_deref().map(shown), |d, n| {
                d.child(line("note", p.ink_2, n))
            })
            .when_some(t.error.as_deref().map(shown), |d, e| {
                d.child(line("error", p.danger, e))
            })
            .when(self.cancel_asked.as_deref() == Some(id), |d| {
                d.child(self.render_cancel_question(t, cx))
            })
            .into_any_element()
    }

    /// No direct connection: why that matters, what to check, and the choice
    /// to go on anyway. Nothing is sent until then.
    fn render_relay_question(
        &self,
        t: &TransferInfo,
        relay: &ConnInfo,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = Palette::get(cx);
        let (retry, allow) = (t.id.clone(), t.id.clone());
        let why = s::relay_advice(&t.peer_name, relay.same_network);
        let small = |id: &str, content: String| {
            div()
                .text_size(px(12.))
                .child(selectable(format!("relay-{id}-{}", t.id), content))
        };
        h_flex()
            .items_start()
            .gap(px(12.))
            .p(px(14.))
            .rounded(px(8.))
            .bg(p.signal.opacity(0.16))
            .border_1()
            .border_color(p.signal)
            .child(
                svg()
                    .path(style::icon::LINK_RELAY)
                    .w(px(26.))
                    .h(px(10.))
                    .mt(px(5.))
                    .flex_shrink_0()
                    .text_color(p.ink),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(selectable(
                                format!("relay-title-{}", t.id),
                                s::no_direct(&t.peer_name),
                            )),
                    )
                    .child(small("why", why))
                    .child(small("auto", s::relay_keeps_trying().to_owned()))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .mt(px(4.))
                            .child(
                                Button::new(SharedString::from(format!("relay-retry-{}", t.id)))
                                    .label(s::relay_look_again())
                                    .primary()
                                    .on_click(cx.listener(move |app, _, window, cx| {
                                        app.act(
                                            Request::Relay {
                                                id: retry.clone(),
                                                allow: false,
                                            },
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("relay-allow-{}", t.id)))
                                    .label(s::relay_anyway())
                                    .on_click(cx.listener(move |app, _, window, cx| {
                                        app.act(
                                            Request::Relay {
                                                id: allow.clone(),
                                                allow: true,
                                            },
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("relay-help-{}", t.id)))
                                    .label(if self.relay_help_open {
                                        s::relay_help_hide()
                                    } else {
                                        s::relay_help()
                                    })
                                    .ghost()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.relay_help_open = !app.relay_help_open;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(self.relay_help_open, |d| {
                        d.child(relay_help(&t.id, &t.peer_name, &p))
                    }),
            )
    }

    /// Under a transfer after "Cancel": what would be lost.
    fn render_cancel_question(&self, t: &TransferInfo, cx: &mut Context<Self>) -> Div {
        let id = t.id.clone();
        question(
            s::cancel_title().to_owned(),
            s::cancel_text(t.direction, &t.peer_name, t.done_bytes),
            Button::new("cancel-keep")
                .label(s::keep_going())
                .on_click(cx.listener(|app, _, _, cx| {
                    app.cancel_asked = None;
                    cx.notify();
                })),
            Button::new("cancel-confirm")
                .label(s::cancel_confirm())
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.cancel_asked = None;
                    app.act(Request::Cancel { id: id.clone() }, window, cx);
                    cx.notify();
                })),
            &Palette::get(cx),
        )
    }

    /// An incoming request, on the inverted band: the one thing on the page
    /// that waits for you.
    fn render_request(&self, t: &TransferInfo, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::get(cx);
        let (a, b, c) = (t.id.clone(), t.id.clone(), t.id.clone());
        let id = &t.id;
        let on_band = |color: Hsla| {
            ButtonCustomVariant::new(cx)
                .color(gpui_kit::transparent_black())
                .foreground(color)
                .hover(p.bg.opacity(0.12))
                .active(p.bg.opacity(0.2))
                .shadow(false)
        };
        let (reject_style, plain_style) = (on_band(p.danger_on_band), on_band(p.bg));
        // "Felipe PC wants to send movie.mov 50 GB, 1 file", flowing onto
        // more lines as needed; a long name wraps instead of being cut.
        let sentence = h_flex()
            .flex_wrap()
            .gap_x(px(4.))
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(selectable(format!("from-{}", t.id), t.peer_name.clone())),
            )
            .child(selectable(format!("wants-{}", t.id), s::wants_to_send()))
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(selectable(
                        format!("label-{}", t.id),
                        lang::label(&t.label).into_owned(),
                    )),
            )
            .child(
                div()
                    .opacity(0.7)
                    .font_features(tabular())
                    .child(selectable(
                        format!("size-{}", t.id),
                        format!(
                            "{}, {}",
                            format_bytes(t.total_bytes),
                            s::files(t.file_count)
                        ),
                    )),
            );
        let buttons = h_flex()
            .flex_wrap()
            .gap(px(12.))
            .gap_y(px(6.))
            .child(
                Button::new(SharedString::from(format!("reject-{id}")))
                    .label(s::reject())
                    .custom(reject_style)
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.act(Request::Reject { id: c.clone() }, window, cx)
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("accept-to-{id}")))
                    .label(s::accept_to())
                    .custom(plain_style)
                    .border_1()
                    .border_color(p.bg.opacity(0.35))
                    .on_click(
                        cx.listener(move |app, _, window, cx| app.accept_to(b.clone(), window, cx)),
                    ),
            )
            .child(
                Button::new(SharedString::from(format!("accept-{id}")))
                    .label(s::accept())
                    .primary()
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.act(
                            Request::Accept {
                                id: a.clone(),
                                dest_dir: None,
                            },
                            window,
                            cx,
                        )
                    })),
            );
        h_flex()
            .gap(px(12.))
            .pl(px(12.))
            .pr(px(8.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(p.ink)
            .text_color(p.bg)
            .child(dir_glyph(Direction::Receive, 16., p.bg, &p))
            .child(wrapping_row(sentence, [buttons]))
            .into_any_element()
    }

    /// Incoming requests, above whatever page is open: they wait for an
    /// answer.
    fn render_requests(&self, cx: &mut Context<Self>) -> Option<Div> {
        let requests: Vec<_> = self
            .transfers
            .iter()
            .filter(|t| t.status == TransferStatus::PendingAccept)
            .map(|t| self.render_request(t, cx))
            .collect();
        (!requests.is_empty()).then(|| v_flex().gap(px(6.)).children(requests))
    }

    /// Unfinished transfers grouped by direction and
    /// contact; the open contact's groups come first.
    fn render_queue(&self, open: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let mut col = v_flex().gap(px(10.));

        let mut groups: Vec<((bool, Direction, String), Vec<TransferInfo>)> = Vec::new();
        for t in self
            .transfers
            .iter()
            .filter(|t| t.status != TransferStatus::PendingAccept)
        {
            let key = (t.peer_id != open, t.direction, t.peer_id.clone());
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, list)) => list.push(t.clone()),
                None => groups.push((key, vec![t.clone()])),
            }
        }
        groups.sort_by(|((o1, d1, _), l1), ((o2, d2, _), l2)| {
            (o1, *d1 == Direction::Receive, &l1[0].peer_name).cmp(&(
                o2,
                *d2 == Direction::Receive,
                &l2[0].peer_name,
            ))
        });

        if groups.is_empty() {
            let name = self
                .contacts
                .iter()
                .find(|c| c.node_id == open)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            col = col.child(
                div()
                    .mt(px(8.))
                    .text_size(px(12.))
                    .text_color(p.ink_3)
                    .child(text(s::no_transfers_hint(&name))),
            );
        }
        for ((_, direction, _), list) in groups {
            let peer = list[0].peer_name.clone();
            let title = match direction {
                Direction::Send => s::sending_to(&peer),
                Direction::Receive => s::receiving_from(&peer),
            };
            let mut rows = v_flex().gap(px(8.));
            for t in &list {
                rows = rows.child(self.render_transfer(t, cx));
            }
            col = col
                .child(
                    h_flex()
                        .mt(px(10.))
                        .gap(px(7.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(dir_glyph(direction, 15., p.ink, &p))
                        .child(text(title))
                        .child(
                            div()
                                .text_color(p.ink_3)
                                .font_weight(FontWeight::NORMAL)
                                .child(text(list.len().to_string())),
                        ),
                )
                .child(rows);
        }
        col
    }

    fn render_contact_page(&mut self, node_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(c) = self.contacts.iter().find(|c| c.node_id == node_id).cloned() else {
            return div().child(text(s::select_contact())).into_any_element();
        };
        let p = Palette::get(cx);
        let (id_files, id_folder) = (c.node_id.clone(), c.node_id.clone());

        let title: AnyElement = if self.renaming {
            h_flex()
                .gap(px(6.))
                .child(div().w(px(220.)).child(field(&self.rename_input)))
                .child(
                    Button::new("rename-save")
                        .label(s::save())
                        .on_click(cx.listener(|app, _, window, cx| app.save_rename(window, cx))),
                )
                .child(
                    Button::new("rename-cancel")
                        .label(s::cancel())
                        .ghost()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.renaming = false;
                            cx.notify();
                        })),
                )
                .into_any_element()
        } else {
            page_title(&c.name, &p).into_any_element()
        };
        let state = if c.online { s::online() } else { s::offline() };
        let head = h_flex()
            .gap(px(12.))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .flex_wrap()
                    .gap_x(px(12.))
                    .gap_y(px(2.))
                    .child(title)
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(p.ink_2)
                            .child(online_dot(c.online, &p))
                            .child(text(state))
                            .when(c.auto_accept, |d| d.child(text(s::auto_accept_on()))),
                    ),
            )
            .child(self.contact_menu(&c, cx));

        let drop_zone = h_flex()
            .id("drop-zone")
            .gap(px(14.))
            .px(px(18.))
            .py(px(18.))
            .rounded(px(8.))
            .border(px(1.5))
            .border_dashed()
            .border_color(p.ink_3)
            .bg(p.surface)
            // The drop itself is handled by the whole page (`render`).
            .drag_over::<ExternalPaths>(|style, _, _, cx| {
                let p = Palette::get(cx);
                style.bg(p.signal.opacity(0.1)).border_color(p.ink)
            })
            .child(dir_glyph(Direction::Send, 32., p.ink, &p))
            .child(wrapping_row(
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text(s::drop_title())),
                    )
                    .when(c.online, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.ink_2)
                                .child(selectable("drop-hint", s::drop_hint(&c.name))),
                        )
                    })
                    .when(!c.online, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.ink_2)
                                .child(selectable("offline-hint", s::offline_hint(&c.name))),
                        )
                    }),
                [h_flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(
                        Button::new("choose-folder")
                            .label(s::choose_folder())
                            .tooltip(s::key_shift("O"))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.pick_and_send(id_folder.clone(), true, window, cx)
                            })),
                    )
                    .child(
                        Button::new("choose-files")
                            .label(s::choose_files())
                            .primary()
                            .tooltip(s::key("O"))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.pick_and_send(id_files.clone(), false, window, cx)
                            })),
                    )],
            ));

        v_flex()
            .gap(px(12.))
            .child(head)
            .when(self.remove_armed, |d| {
                d.child(self.render_remove_question(&c, cx))
            })
            .child(drop_zone)
            .child(self.render_queue(node_id, cx))
            .child(self.render_recent(&c, cx))
            .into_any_element()
    }

    /// "Manage contact": what is needed once in a while.
    fn contact_menu(&self, c: &Contact, cx: &mut Context<Self>) -> impl IntoElement {
        let (app, c) = (cx.entity(), c.clone());
        Button::new("manage-contact")
            .label(s::manage_contact())
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let (rename, trust, remove) = (app.clone(), app.clone(), app.clone());
                let (name, id, node, auto) = (
                    c.name.clone(),
                    c.node_id.clone(),
                    c.node_id.clone(),
                    c.auto_accept,
                );
                menu.item(
                    PopupMenuItem::new(s::rename()).on_click(move |_, window, cx| {
                        rename.update(cx, |app, cx| {
                            app.rename_input.update(cx, |i, cx| {
                                i.set_value(name.clone(), window, cx);
                                i.focus(window, cx);
                            });
                            app.renaming = true;
                            cx.notify();
                        })
                    }),
                )
                .item(
                    PopupMenuItem::new(s::auto_accept_label())
                        .checked(auto)
                        .on_click(move |_, window, cx| {
                            trust.update(cx, |app, cx| {
                                app.act(
                                    Request::ContactTrust {
                                        contact: id.clone(),
                                        auto_accept: !auto,
                                    },
                                    window,
                                    cx,
                                )
                            })
                        }),
                )
                .item(
                    PopupMenuItem::new(s::copy_id()).on_click(move |_, window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(node.clone()));
                        window.push_notification(Notification::success(s::id_copied()), cx);
                    }),
                )
                .separator()
                .item(PopupMenuItem::new(s::remove()).on_click(move |_, _, cx| {
                    remove.update(cx, |app, cx| {
                        app.remove_armed = true;
                        cx.notify();
                    })
                }))
            })
    }

    fn render_remove_question(&self, c: &Contact, cx: &mut Context<Self>) -> Div {
        let (id, name) = (c.node_id.clone(), c.name.clone());
        let p = Palette::get(cx);
        question(
            s::remove_title(&c.name),
            s::remove_text().to_owned(),
            Button::new("remove-keep")
                .label(s::keep_contact())
                .on_click(cx.listener(|app, _, _, cx| {
                    app.remove_armed = false;
                    cx.notify();
                })),
            Button::new("remove-confirm")
                .label(s::remove_confirm())
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.remove_armed = false;
                    let name = name.clone();
                    app.call(
                        Request::ContactRemove {
                            contact: id.clone(),
                        },
                        window,
                        cx,
                        move |_, _, window, cx| {
                            window.push_notification(
                                Notification::success(s::contact_removed(&name)),
                                cx,
                            )
                        },
                    );
                    cx.notify();
                })),
            &p,
        )
        .p(px(14.))
        .rounded(px(8.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
    }

    /// The last few finished transfers with this contact.
    fn render_recent(&self, c: &Contact, cx: &mut Context<Self>) -> AnyElement {
        const RECENT: usize = 5;
        let recent: Vec<TransferInfo> = self
            .history
            .iter()
            .filter(|t| t.peer_id == c.node_id)
            .take(RECENT)
            .cloned()
            .collect();
        if recent.is_empty() {
            return div().into_any_element();
        }
        let p = Palette::get(cx);
        let name = c.name.clone();
        let mut rows = v_flex().border_b_1().border_color(p.line);
        for t in &recent {
            rows = rows.child(self.render_history_row(t, cx));
        }
        v_flex()
            .mt(px(10.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(small_label(s::recent(), &p))
                    .child(div().flex_1())
                    .child(
                        Button::new("see-all")
                            .label(s::see_all())
                            .ghost()
                            .small()
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.clear_filters(window, cx);
                                let name = name.clone();
                                app.history_search
                                    .update(cx, |i, cx| i.set_value(name, window, cx));
                                app.go(Page::History, cx);
                            })),
                    ),
            )
            .child(rows)
            .into_any_element()
    }

    fn render_pair_confirm(&self, pp: &PendingPair, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::get(cx);
        let (id_ok, id_no) = (pp.id.clone(), pp.id.clone());
        let input = self.pair_name_inputs.get(&pp.id).cloned();
        let mut card = v_flex()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(8.))
            .bg(p.ink)
            .text_color(p.bg)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text(s::confirm_title())),
            )
            .child(div().text_size(px(12.)).opacity(0.75).child(format!(
                "{}: {}",
                pp.remote_name,
                s::confirm_text()
            )))
            .child(
                div()
                    .font_family(style::FONT_WIDE)
                    .text_size(px(22.))
                    .child(selectable(
                        format!("fingerprint-{}", pp.id),
                        pp.fingerprint.to_uppercase(),
                    )),
            );
        if let Some(input) = &input {
            card = card.child(
                div()
                    .w(px(280.))
                    .rounded(px(6.))
                    .bg(p.surface)
                    .text_color(p.ink)
                    .child(field(input)),
            );
        }
        card.child(
            h_flex()
                .gap(px(6.))
                .child(
                    Button::new(SharedString::from(format!("pair-ok-{}", pp.id)))
                        .label(s::words_match())
                        .primary()
                        .on_click(cx.listener(move |app, _, window, cx| {
                            app.confirm_pair(id_ok.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("pair-no-{}", pp.id)))
                        .label(s::reject())
                        .custom(
                            ButtonCustomVariant::new(cx)
                                .color(gpui_kit::transparent_black())
                                .foreground(p.danger_on_band)
                                .hover(p.bg.opacity(0.12))
                                .active(p.bg.opacity(0.2))
                                .shadow(false),
                        )
                        .on_click(cx.listener(move |app, _, window, cx| {
                            let id = id_no.clone();
                            app.pending_pairs.retain(|p| p.id != id);
                            app.act(Request::PairReject { id }, window, cx);
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
    }

    fn render_add_contact(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::get(cx);
        let mut col = v_flex()
            .gap(px(14.))
            .max_w(px(720.))
            .child(page_title(s::pair_title(), &p));
        if !self.pending_pairs.is_empty() {
            // The only thing to do now; the rest would distract.
            for pp in self.pending_pairs.clone() {
                col = col.child(self.render_pair_confirm(&pp, cx));
            }
            return col.into_any_element();
        }
        let have = self.have_code;
        col = col
            .child(div().text_color(p.ink_2).child(text(s::pair_intro())))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .child(
                        choice_card(
                            "pair-start",
                            s::pair_start(),
                            s::pair_start_text(),
                            !have,
                            &p,
                        )
                        .on_click(cx.listener(|app, _, window, cx| {
                            app.have_code = false;
                            app.ensure_pair_code(window, cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        choice_card("pair-have", s::pair_have(), s::pair_have_text(), have, &p)
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.have_code = true;
                                app.code_input.update(cx, |i, cx| i.focus(window, cx));
                                cx.notify();
                            })),
                    ),
            );
        let steps = if have {
            self.render_use_code(&p, cx)
        } else {
            self.render_share_code(&p, cx)
        };
        col.child(
            steps
                .gap(px(20.))
                .p(px(18.))
                .rounded(px(8.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(p.ink_2)
                .child(text(s::pair_both())),
        )
        .into_any_element()
    }

    /// Steps for the device that shows its code.
    fn render_share_code(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let renew = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            Button::new(id)
                .label(label)
                .on_click(cx.listener(|app, _, window, cx| app.create_code(window, cx)))
        };
        let left = |at: i64| at - now_secs();
        let code: AnyElement = match self.pair_code.clone() {
            None => div()
                .text_color(p.ink_2)
                .child(text(s::loading()))
                .into_any_element(),
            Some((_, at)) if left(at) <= 0 => h_flex()
                .flex_wrap()
                .gap(px(10.))
                .child(text(s::code_expired()))
                .child(renew("create-code", s::create_code(), cx).primary())
                .into_any_element(),
            Some((code, at)) => {
                let copy = code.clone();
                h_flex()
                    .flex_wrap()
                    .gap(px(14.))
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(260.))
                            .gap(px(8.))
                            .child(
                                // Groups separated by spaces so the code
                                // wraps; it is parsed either way.
                                div()
                                    .p(px(10.))
                                    .rounded(px(6.))
                                    .bg(p.sunken)
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(12.))
                                    .child(text(code.replace('-', " "))),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(
                                        Button::new("copy-code")
                                            .label(s::copy_code())
                                            .primary()
                                            .on_click(cx.listener(move |_, _, window, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    copy.clone(),
                                                ));
                                                window.push_notification(
                                                    Notification::success(s::copied()),
                                                    cx,
                                                );
                                            })),
                                    )
                                    .child(renew("new-code", s::new_code(), cx).ghost())
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(p.ink_2)
                                            .font_features(tabular())
                                            .child(selectable(
                                                "code-expiry",
                                                s::expires_in(left(at)),
                                            )),
                                    ),
                            ),
                    )
                    .children(qr::qr(&code).map(|qr| {
                        // The other way to do this step, not one more thing
                        // to do.
                        v_flex()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(text(s::or_scan_qr())),
                            )
                            .child(qr)
                    }))
                    .into_any_element()
            }
        };
        v_flex()
            .child(step(1, s::step_copy(), code, p))
            .child(step(
                2,
                s::step_paste(),
                step_text(s::step_paste_text(), p),
                p,
            ))
            .child(step(
                3,
                s::step_words(),
                step_text(s::step_words_text(), p),
                p,
            ))
    }

    /// Steps for the device that got a code.
    fn render_use_code(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let field = v_flex()
            .gap(px(6.))
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(6.))
                            .when(self.code_error.is_some(), |d| {
                                d.border_1().border_color(p.danger)
                            })
                            .child(field(&self.code_input)),
                    )
                    .child(
                        Button::new("join")
                            .label(s::connect())
                            .primary()
                            .on_click(cx.listener(|app, _, window, cx| app.join_code(window, cx))),
                    ),
            )
            .children(self.code_error.clone().map(|e| {
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.danger)
                    .child(selectable("code-error", e))
            }));
        v_flex()
            .child(step(1, s::step_paste_here(), field.into_any_element(), p))
            .child(step(
                2,
                s::step_words(),
                step_text(s::step_words_here(), p),
                p,
            ))
    }

    /// One finished transfer: direction, name and contact, size, how it
    /// ended, when, and what you can still do with it.
    fn render_history_row(&self, t: &TransferInfo, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::get(cx);
        let percent = t.percent().floor();
        let error = t.error.as_deref().map(shown);
        let (headline, detail, color) = match t.status {
            TransferStatus::Completed => (s::completed().to_owned(), None, p.ink),
            TransferStatus::Failed => (s::failed_at(percent), error, p.danger),
            TransferStatus::Rejected => (
                match t.direction {
                    Direction::Send => s::rejected_by(&t.peer_name),
                    Direction::Receive => s::rejected_by_you().to_owned(),
                },
                error,
                match t.direction {
                    Direction::Send => p.danger,
                    Direction::Receive => p.ink_2,
                },
            ),
            TransferStatus::Cancelled => (s::cancelled_at(percent), error, p.ink_2),
            other => (s::status(other).to_owned(), error, p.ink_2),
        };
        // "Rejected by Ana" is both the outcome and the stored reason.
        let detail = detail.filter(|d| *d != headline);
        let (big, small) = amount_parts(None, t.total_bytes);
        let when = local_time(t.finished_at.unwrap_or(t.created_at))
            .map(|d| d.format("%H:%M").to_string())
            .unwrap_or_default();
        let who = match t.direction {
            Direction::Send => s::sent_to(&t.peer_name, t.file_count),
            Direction::Receive => s::received_from(&t.peer_name, t.file_count),
        };
        let open = self.expanded.contains_key(&t.id);
        let id = t.id.clone();

        let name = v_flex()
            .gap(px(2.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(selectable(
                format!("label-{}", t.id),
                lang::label(&t.label).into_owned(),
            )))
            .child(
                h_flex()
                    .gap(px(8.))
                    .min_w_0()
                    .flex_wrap()
                    .text_size(px(12.))
                    .text_color(p.ink_3)
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(selectable(format!("who-{}", t.id), who)),
                    )
                    .children(t.conn.as_ref().map(|c| conn_tag(&t.id, c, &p))),
            );
        let columns = [
            div()
                .w(px(84.))
                .flex_shrink_0()
                .child(amount(&t.id, big, small, &p)),
            v_flex()
                .w(px(168.))
                .flex_shrink_0()
                .text_size(px(12.))
                .line_height(px(16.))
                .child(
                    div()
                        .text_color(color)
                        .child(selectable(format!("outcome-{}", t.id), headline)),
                )
                .when_some(detail, |d, detail| {
                    d.child(
                        div()
                            .text_color(p.ink_2)
                            .line_clamp(2)
                            .child(selectable(format!("detail-{}", t.id), detail)),
                    )
                })
                .when_some(
                    t.stats.filter(|_| t.status == TransferStatus::Completed),
                    |d, st| {
                        d.child(div().text_color(p.ink_2).font_features(tabular()).child(
                            selectable(format!("speed-{}", t.id), s::average_speed(st.avg_bps)),
                        ))
                    },
                ),
            div()
                .w(px(40.))
                .flex_shrink_0()
                .text_right()
                .text_size(px(12.))
                .text_color(p.ink_3)
                .font_features(tabular())
                .child(selectable(format!("when-{}", t.id), when)),
            h_flex()
                .w(px(172.))
                .flex_shrink_0()
                .gap(px(2.))
                .justify_end()
                .children(self.history_action(t, cx))
                .child(
                    Button::new(SharedString::from(format!("details-{}", t.id)))
                        .label(if open {
                            s::hide_details()
                        } else {
                            s::details()
                        })
                        .ghost()
                        .on_click(cx.listener(move |app, _, window, cx| {
                            app.toggle_details(id.clone(), window, cx)
                        })),
                ),
        ];

        v_flex()
            .border_t_1()
            .border_color(p.line)
            .child(
                h_flex()
                    .gap(px(14.))
                    .py(px(8.))
                    .px(px(2.))
                    .child(dir_glyph(t.direction, 16., p.ink, &p))
                    .child(wrapping_row(name, columns)),
            )
            .when(open, |d| {
                d.child(self.render_details(t, self.expanded.get(&t.id).cloned().flatten(), cx))
            })
            .into_any_element()
    }

    /// Under a history row: the whole error, when, where the files are,
    /// the files, and removing the row.
    fn render_details(
        &self,
        t: &TransferInfo,
        details: Option<TransferDetails>,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = Palette::get(cx);
        let col = v_flex()
            .gap(px(8.))
            .pl(px(32.))
            .pr(px(2.))
            .pb(px(12.))
            .text_size(px(12.))
            .text_color(p.ink_2);
        let Some(d) = details else {
            return col.child(text(s::loading()));
        };
        let heading = |label: String| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.ink)
                .child(selectable(format!("{label}-{}", t.id), label))
        };
        let id = t.id.clone();

        let timing = match (local_time(t.created_at), t.finished_at.and_then(local_time)) {
            (Some(start), Some(end)) => {
                let same_day = start.date_naive() == end.date_naive();
                let took =
                    format_duration(end.signed_duration_since(start).num_seconds().max(0) as u64);
                Some(s::timing(
                    &s::day_and_time(start),
                    &if same_day {
                        end.format("%H:%M").to_string()
                    } else {
                        s::day_and_time(end)
                    },
                    &took,
                ))
            }
            _ => None,
        };

        let mut files = v_flex().gap(px(2.));
        for (i, f) in d.files.iter().take(DETAILS_FILES_SHOWN).enumerate() {
            files = files.child(
                h_flex()
                    .gap(px(8.))
                    .items_start()
                    .child(
                        div()
                            .w(px(10.))
                            .flex_shrink_0()
                            .text_color(if f.done { p.ink } else { p.ink_3 })
                            .child(if f.done { "✓" } else { "·" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(selectable(format!("file-{id}-{i}"), f.path.clone())),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(p.ink_3)
                            .font_features(tabular())
                            .child(selectable(format!("fsize-{id}-{i}"), format_bytes(f.size))),
                    ),
            );
        }
        let more = d.files.len().saturating_sub(DETAILS_FILES_SHOWN) as u64 + d.more_files;

        let has_location = !d.locations.is_empty();
        let (show, remove) = (t.clone(), t.id.clone());
        // A rejection's reason is already the row's outcome.
        let error = t
            .error
            .as_deref()
            .map(shown)
            .filter(|_| t.status != TransferStatus::Rejected);
        col.when_some(error, |c, e| {
            c.child(
                div()
                    .text_color(p.danger)
                    .child(selectable(format!("error-full-{id}"), e)),
            )
        })
        .when_some(timing, |c, timing| {
            c.child(selectable(format!("timing-{id}"), timing))
        })
        .when_some(t.stats, |c, st| {
            c.child(
                h_flex()
                    .flex_wrap()
                    .gap_x(px(24.))
                    .gap_y(px(6.))
                    .child(figure(
                        format!("d-avg-{id}"),
                        s::speed_average(),
                        format!("{}/s", format_bytes(st.avg_bps)),
                        &p,
                    ))
                    .child(figure(
                        format!("d-peak-{id}"),
                        s::speed_peak(),
                        format!("{}/s", format_bytes(st.peak_bps)),
                        &p,
                    ))
                    .child(figure(
                        format!("d-time-{id}"),
                        s::time_moving(),
                        s::short_time(st.active_ms),
                        &p,
                    )),
            )
        })
        .child(
            v_flex()
                .gap(px(2.))
                .child(heading(s::on_this_device().to_owned()))
                .when(!has_location, |c| c.child(text(s::not_on_device())))
                .children(d.locations.iter().enumerate().map(|(i, l)| {
                    div().child(selectable(format!("location-{id}-{i}"), l.clone()))
                })),
        )
        .child(
            v_flex()
                .gap(px(2.))
                .child(heading(s::file_count_title(t.file_count)))
                .child(files)
                .when(more > 0, |c| c.child(text(s::more_files(more)))),
        )
        .child(
            h_flex()
                .gap(px(6.))
                .when(has_location, |c| {
                    c.child(
                        Button::new(SharedString::from(format!("details-show-{id}")))
                            .label(s::show_in_folder())
                            .small()
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.show_in_folder(&show, window, cx)
                            })),
                    )
                })
                .child(
                    Button::new(SharedString::from(format!("details-remove-{id}")))
                        .label(s::remove_from_history())
                        .small()
                        .custom(danger_ghost(&p, cx))
                        .on_click(cx.listener(move |app, _, window, cx| {
                            app.remove_from_history(remove.clone(), window, cx)
                        })),
                ),
        )
    }

    fn render_history(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::get(cx);
        let armed = self.clear_armed;
        let clear = Button::new("clear-history")
            .label(if armed {
                s::clear_history_confirm()
            } else {
                s::clear_history()
            })
            .when(armed, |b| b.custom(danger_ghost(&p, cx)))
            .when(!armed, |b| b.ghost())
            .disabled(self.history.is_empty())
            .on_click(cx.listener(|app, _, window, cx| {
                if !app.clear_armed {
                    app.clear_armed = true;
                    cx.notify();
                    return;
                }
                app.clear_armed = false;
                app.call(Request::ClearHistory, window, cx, |app, _, window, cx| {
                    app.history.clear();
                    app.expanded.clear();
                    window.push_notification(Notification::success(s::history_cleared()), cx);
                    cx.notify();
                })
            }));
        let meta = div()
            .text_size(px(12.))
            .text_color(p.ink_2)
            .child(text(s::history_meta()));
        let mut col = v_flex().gap(px(10.)).child(page_head(
            s::history(),
            Some(meta.into_any_element()),
            Some(clear.into_any_element()),
            &p,
        ));
        if self.history.is_empty() {
            return col
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.ink_3)
                        .child(text(s::no_history())),
                )
                .into_any_element();
        }

        let dir = self.history_dir;
        let directions = [
            ("dir-all", s::filter_all(), None),
            ("dir-sent", s::filter_sent(), Some(Direction::Send)),
            (
                "dir-received",
                s::filter_received(),
                Some(Direction::Receive),
            ),
        ]
        .map(|(id, label, value)| {
            segment(id, label, dir == value, &p, cx).on_click(cx.listener(move |app, _, _, cx| {
                app.history_dir = value;
                cx.notify();
            }))
        });
        col = col.child(
            h_flex()
                .flex_wrap()
                .gap_x(px(14.))
                .gap_y(px(6.))
                .child(div().w(px(260.)).child(
                    field(&self.history_search).cleanable(true).prefix(glyph(
                        style::icon::SEARCH,
                        13.,
                        p.ink_3,
                    )),
                ))
                .child(segmented(&p).children(directions))
                .child(
                    Checkbox::new("only-problems")
                        .label(s::filter_problems())
                        .checked(self.history_problems)
                        .on_change(cx.listener(|app, on: &bool, _, cx| {
                            app.history_problems = *on;
                            cx.notify();
                        })),
                ),
        );

        let list = self.filtered_history(cx);
        if list.is_empty() {
            col = col.child(
                h_flex()
                    .gap(px(10.))
                    .mt(px(6.))
                    .text_size(px(12.))
                    .text_color(p.ink_3)
                    .child(text(s::no_matches()))
                    .child(
                        Button::new("clear-filters")
                            .label(s::clear_filters())
                            .small()
                            .on_click(
                                cx.listener(|app, _, window, cx| app.clear_filters(window, cx)),
                            ),
                    ),
            );
        }

        let today = chrono::Local::now().date_naive();
        let mut day: Option<chrono::NaiveDate> = None;
        let mut rows: Option<Div> = None;
        for t in list {
            let date = local_time(t.finished_at.unwrap_or(t.created_at)).map(|d| d.date_naive());
            if rows.is_none() || date != day {
                if let Some(r) = rows.take() {
                    col = col.child(r);
                }
                day = date;
                col = col.child(
                    div()
                        .mt(px(10.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text(date.map(|d| day_label(d, today)).unwrap_or_default())),
                );
                rows = Some(v_flex().border_b_1().border_color(p.line));
            }
            let row = self.render_history_row(&t, cx);
            rows = rows.map(|r| r.child(row));
        }
        if let Some(r) = rows {
            col = col.child(r);
        }
        // The service may hold older ones than were loaded.
        if self.history_more {
            col = col.child(
                h_flex().child(
                    Button::new("history-more")
                        .label(s::show_more())
                        .ghost()
                        .on_click(cx.listener(|app, _, window, cx| {
                            app.history_limit += HISTORY_PAGE;
                            app.load_history(window, cx);
                        })),
                ),
            );
        }
        col.into_any_element()
    }

    /// Deletes this device's data after a second click, then quits.
    fn reset_button(&mut self, cx: &mut Context<Self>) -> Button {
        let p = Palette::get(cx);
        let label = if self.resetting {
            s::resetting()
        } else if self.reset_armed {
            s::reset_confirm()
        } else {
            s::reset()
        };
        Button::new("reset-device")
            .label(label)
            .disabled(self.resetting)
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(gpui_kit::transparent_black())
                    .foreground(p.danger)
                    .hover(p.danger.opacity(0.1))
                    .active(p.danger.opacity(0.18))
                    .shadow(false),
            )
            .on_click(cx.listener(|app, _, window, cx| {
                if !app.reset_armed {
                    app.reset_armed = true;
                    cx.notify();
                    return;
                }
                app.reset_armed = false;
                app.resetting = true;
                tracing::info!("deleting this device's data from the app");
                cx.notify();
                app.call(Request::Reset, window, cx, |_, _, _, cx| {
                    tracing::info!("this device's data was deleted; quitting");
                    cx.quit();
                });
            }))
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::get(cx);
        let tab = self.settings_tab;
        let tabs = [
            ("tab-general", s::tab_general(), SettingsTab::General),
            ("tab-network", s::tab_network(), SettingsTab::Network),
            ("tab-advanced", s::tab_advanced(), SettingsTab::Advanced),
            ("tab-about", s::tab_about(), SettingsTab::About),
        ]
        .map(|(id, label, value)| {
            segment(id, label, tab == value, &p, cx).on_click(cx.listener(move |app, _, _, cx| {
                app.settings_tab = value;
                app.disarm();
                cx.notify();
            }))
        });
        let restart = self.restarting || self.status.as_ref().is_some_and(|st| st.restart_needed);
        v_flex()
            .gap(px(14.))
            .max_w(px(720.))
            .child(page_title(s::settings(), &p))
            .child(h_flex().child(segmented(&p).children(tabs)))
            .when(restart, |d| d.child(self.render_restart(&p, cx)))
            .child(match tab {
                SettingsTab::General => self.settings_general(&p, cx),
                SettingsTab::Network => self.settings_network(&p, cx),
                SettingsTab::Advanced => self.settings_advanced(&p, cx),
                SettingsTab::About => self.settings_about(&p, cx),
            })
            .into_any_element()
    }

    /// A changed setting waits for a restart of the service.
    fn render_restart(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        h_flex()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(p.surface)
            .border_2()
            .border_color(p.ink)
            .child(wrapping_row(
                v_flex()
                    .gap(px(1.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text(s::restart_title())),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.ink_2)
                            .child(text(s::restart_text())),
                    ),
                [div().child(
                    Button::new("restart-service")
                        .label(s::restart_now())
                        .primary()
                        .loading(self.restarting)
                        .disabled(self.restarting)
                        .on_click(
                            cx.listener(|app, _, window, cx| app.restart_service(window, cx)),
                        ),
                )],
            ))
    }

    fn config_switch(&self, key: &'static str, cx: &mut Context<Self>) -> Switch {
        Switch::new(key)
            .checked(self.config_bool(key))
            .on_click(cx.listener(move |app, on: &bool, window, cx| {
                app.set_config(key, on.to_string(), window, cx)
            }))
    }

    fn settings_general(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let download = self
            .status
            .as_ref()
            .map(|st| st.download_dir.clone())
            .unwrap_or_default();
        let current = self.config_str("theme");
        let themes = segmented(p).children(
            [
                ("theme-system", s::theme_system(), "system"),
                ("theme-light", s::theme_light(), "light"),
                ("theme-dark", s::theme_dark(), "dark"),
            ]
            .map(|(id, label, value)| {
                let selected = current == value || (value == "system" && current.is_empty());
                segment(id, label, selected, p, cx).on_click(cx.listener(
                    move |app, _, window, cx| app.set_config("theme", value.to_owned(), window, cx),
                ))
            }),
        );
        let current = self.config_str("language");
        let languages = segmented(p).children(
            [
                ("lang-system", s::theme_system(), "system"),
                // Each in its own language, to find it from any other.
                ("lang-en", "English", "en"),
                ("lang-es", "Español", "es"),
            ]
            .map(|(id, label, value)| {
                let selected = current == value || (value == "system" && current.is_empty());
                segment(id, label, selected, p, cx).on_click(cx.listener(
                    move |app, _, window, cx| {
                        app.set_config("language", value.to_owned(), window, cx)
                    },
                ))
            }),
        );
        let you = [
            setting(
                s::settings_downloads(),
                download,
                Button::new("change-download").label(s::change()).on_click(
                    cx.listener(|app, _, window, cx| app.choose_download_dir(window, cx)),
                ),
            ),
            setting(
                s::settings_device(),
                s::settings_device_text(),
                div().w(px(220.)).child(field(&self.device_input)),
            ),
            setting(s::settings_appearance(), "", themes),
            setting(s::language_title(), s::language_text(), languages),
        ];
        let mut behaviour = vec![
            setting(
                s::settings_keep_awake(),
                s::settings_keep_awake_text(),
                self.config_switch("keep_awake", cx),
            ),
            setting(
                s::settings_notifications(),
                s::settings_notifications_text(),
                self.config_switch("notifications", cx),
            ),
            setting(
                s::settings_sounds(),
                s::settings_sounds_text(),
                self.config_switch("sounds", cx),
            ),
            setting(
                s::settings_start_login(),
                s::settings_start_login_text(),
                Switch::new("sw-login")
                    .checked(self.start_at_login.unwrap_or(false))
                    .disabled(self.start_at_login.is_none())
                    .on_click(cx.listener(|app, on: &bool, window, cx| {
                        app.toggle_start_at_login(*on, window, cx)
                    })),
            ),
        ];
        if cx.global::<shell::Shell>().has_tray() {
            behaviour.push(setting(
                s::settings_close_to_tray(),
                s::settings_close_to_tray_text(),
                self.config_switch("close_to_tray", cx),
            ));
        }
        v_flex()
            .gap(px(14.))
            .child(setting_group(you, p))
            .child(setting_group(behaviour, p))
    }

    fn settings_network(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let items = [
            setting(
                s::settings_limit(),
                s::settings_limit_text(),
                h_flex()
                    .gap(px(8.))
                    .child(div().w(px(100.)).child(field(&self.limit_input)))
                    .child(text("MB/s")),
            ),
            setting(
                s::settings_direct_only(),
                s::settings_direct_only_note(),
                self.config_switch("direct_only", cx),
            ),
            setting(
                s::settings_ask_relay(),
                s::settings_ask_relay_text(),
                self.config_switch("ask_before_relay", cx),
            ),
            setting(
                s::settings_discovery(),
                s::settings_discovery_text(),
                self.config_switch("discovery", cx),
            ),
            setting(
                s::settings_relay(),
                s::settings_relay_text(),
                div().w(px(260.)).child(field(&self.relay_input)),
            ),
        ];
        v_flex()
            .gap(px(12.))
            .child(setting_group(items, p))
            .child(
                h_flex()
                    .id("relay-info-toggle")
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink_2)
                    .child(if self.relay_info_open { "▾" } else { "▸" })
                    .child(s::relay_info_title())
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.relay_info_open = !app.relay_info_open;
                        cx.notify();
                    })),
            )
            .when(self.relay_info_open, |el| {
                el.child(
                    v_flex()
                        .gap(px(6.))
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.line)
                        .text_size(px(12.))
                        .text_color(p.ink_2)
                        .children(s::relay_info().map(|para| div().child(text(para)))),
                )
            })
    }

    fn settings_advanced(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let items = [
            setting(
                s::settings_congestion_local(),
                s::settings_congestion_local_text(),
                self.congestion_choice("cc-local", "congestion_local", cx),
            ),
            setting(
                s::settings_congestion_internet(),
                s::settings_congestion_internet_text(),
                self.congestion_choice("cc-internet", "congestion_internet", cx),
            ),
            setting(
                s::settings_verify_on_disk(),
                s::settings_verify_on_disk_note(),
                self.config_switch("verify_on_disk", cx),
            ),
        ];
        v_flex().gap(px(10.)).child(setting_group(items, p)).child(
            div()
                .text_size(px(12.))
                .text_color(p.ink_2)
                .child(text(s::settings_congestion_note())),
        )
    }

    fn settings_about(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let node = self
            .status
            .as_ref()
            .map(|st| st.node_id.clone())
            .unwrap_or_default();
        let copied = node.clone();
        let logs = self.logs_dir.clone();
        let logs_text = format!(
            "{}\n{}",
            logs.as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            s::logs_note()
        );
        let items = [
            setting(
                s::settings_logs(),
                logs_text,
                Button::new("open-logs")
                    .label(s::open())
                    .disabled(logs.is_none())
                    .on_click(move |_, _, cx| {
                        if let Some(p) = &logs {
                            tracing::info!("opening the logs folder");
                            cx.open_with_system(p);
                        }
                    }),
            ),
            setting(
                s::settings_node(),
                node,
                Button::new("copy-node")
                    .label(s::copy())
                    .on_click(move |_, window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        window.push_notification(Notification::success(s::id_copied()), cx);
                    }),
            ),
        ];
        let shortcuts = v_flex()
            .gap(px(5.))
            .p(px(14.))
            .rounded(px(8.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text(s::settings_shortcuts())),
            )
            .children(
                s::shortcuts()
                    .into_iter()
                    .enumerate()
                    .map(|(i, (keys, what))| {
                        h_flex()
                            .gap(px(10.))
                            .items_start()
                            .text_size(px(12.))
                            .child(
                                div()
                                    .w(px(130.))
                                    .flex_shrink_0()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(selectable(format!("shortcut-{i}"), keys)),
                            )
                            .child(div().min_w_0().text_color(p.ink_2).child(text(what)))
                    }),
            );
        v_flex()
            .gap(px(14.))
            .child(
                v_flex()
                    .gap(px(6.))
                    .p(px(14.))
                    .rounded(px(8.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.line)
                    .child(self.render_update_check(cx))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.ink_2)
                            .child(text(s::updates_note())),
                    ),
            )
            .child(setting_group(
                [setting(
                    s::settings_auto_check(),
                    s::settings_auto_check_text(),
                    self.config_switch("auto_check_updates", cx),
                )],
                p,
            ))
            .child(setting_group(items, p))
            .child(shortcuts)
            .child(setting_group(
                [setting(
                    s::settings_reset(),
                    s::reset_note(),
                    self.reset_button(cx),
                )],
                p,
            ))
    }

    /// This version, the button, and what the last check found.
    fn render_update_check(&self, cx: &mut Context<Self>) -> Div {
        let p = Palette::get(cx);
        let downloading = matches!(self.update, UpdateCheck::Downloading(_));
        let checking = matches!(self.update, UpdateCheck::Checking);
        let result: Option<AnyElement> = match &self.update {
            UpdateCheck::NotYet | UpdateCheck::Checking => None,
            UpdateCheck::Done(info) | UpdateCheck::Downloading(info) => Some(match &info.newer {
                None => div()
                    .text_size(px(12.))
                    .text_color(p.ink_2)
                    .child(text(s::up_to_date()))
                    .into_any_element(),
                Some(r) => {
                    let url = r.url.clone();
                    let page = Button::new("open-release").on_click(move |_, _, cx| {
                        tracing::info!("opening the release page");
                        cx.open_url(&url);
                    });
                    if r.installable {
                        let info = info.clone();
                        let install = Button::new("install-update")
                            .label(if downloading {
                                s::downloading_update()
                            } else {
                                s::install_update()
                            })
                            .primary()
                            .loading(downloading)
                            .disabled(downloading)
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.install_update(info.clone(), window, cx)
                            }));
                        return self.update_row(
                            checking || downloading,
                            Some(
                                v_flex()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(text(s::update_found(&r.version, r.prerelease))),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(p.ink_2)
                                            .child(text(s::install_update_note())),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(px(8.))
                                            .child(install)
                                            .child(page.label(s::whats_new()).ghost()),
                                    )
                                    .into_any_element(),
                            ),
                            cx,
                        );
                    }
                    h_flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(text(s::update_available(&r.version, r.prerelease))),
                        )
                        .child(page.label(s::open_release()).primary())
                        .into_any_element()
                }
            }),
            UpdateCheck::Failed(msg) => Some(
                div()
                    .text_size(px(12.))
                    .text_color(p.danger)
                    .child(text(lang::message(msg).into_owned()))
                    .into_any_element(),
            ),
        };
        self.update_row(checking, result, cx)
    }

    /// The version and the button, over `result`.
    fn update_row(&self, busy: bool, result: Option<AnyElement>, cx: &mut Context<Self>) -> Div {
        let checking = matches!(self.update, UpdateCheck::Checking);
        v_flex()
            .gap(px(6.))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_features(tabular())
                            .child(text(s::version_line(gigapair_core::update::CURRENT))),
                    )
                    .child(
                        Button::new("check-updates")
                            .label(s::check_updates())
                            .loading(checking)
                            .disabled(busy)
                            .on_click(
                                cx.listener(|app, _, window, cx| app.check_updates(window, cx)),
                            ),
                    ),
            )
            .children(result)
    }
}

impl Render for GigapairApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let page = match self.page.clone() {
            Page::Contact(id) => self.render_contact_page(&id, cx),
            Page::AddContact => self.render_add_contact(cx),
            Page::History => self.render_history(cx),
            Page::Settings => self.render_settings(cx),
        };

        let mut main = v_flex()
            .id("main")
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(18.))
            .py(px(14.))
            .gap(px(10.))
            .overflow_y_scroll();
        main = main.children(
            self.render_requests(cx)
                .map(|r| r.w_full().max_w(px(1100.))),
        );
        if !self.connected {
            main = main.child(
                h_flex()
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(p.sunken)
                    .text_size(px(12.))
                    .text_color(p.ink_2)
                    .child(text(match &self.last_error {
                        Some(e) => format!("{} ({})", s::connecting_service(), lang::message(e)),
                        None => s::connecting_service().to_owned(),
                    })),
            );
        }
        if let Some(relay) = self.relay_banner.clone() {
            main = main.child(
                v_flex()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(8.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.line)
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(glyph(style::icon::LINK_RELAY, 18., p.ink))
                            .child(text(format!("{} ({relay})", s::relay_slower()))),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.ink_2)
                            .child(text(s::relay_notice())),
                    )
                    .child(
                        h_flex().child(Button::new("dismiss-relay").label(s::dismiss()).on_click(
                            cx.listener(|app, _, window, cx| {
                                app.relay_banner = None;
                                app.act(Request::AckRelayNotice, window, cx);
                                cx.notify();
                            }),
                        )),
                    ),
            );
        }
        let update = self
            .status
            .as_ref()
            .and_then(|st| st.update.as_ref())
            .map(|r| r.version.clone())
            .filter(|v| self.update_dismissed.as_ref() != Some(v))
            .filter(|_| self.page != Page::Settings);
        if let Some(version) = update {
            main =
                main.child(
                    h_flex()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.line)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(text(s::update_found(&version, false))),
                        )
                        .child(Button::new("see-update").label(s::see_update()).on_click(
                            cx.listener(|app, _, window, cx| {
                                app.page = Page::Settings;
                                app.settings_tab = SettingsTab::About;
                                app.check_updates(window, cx);
                            }),
                        ))
                        .child(
                            Button::new("dismiss-update")
                                .label(s::dismiss())
                                .ghost()
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.update_dismissed = Some(version.clone());
                                    cx.notify();
                                })),
                        ),
                );
        }
        if let Page::Contact(id) = self.page.clone() {
            main = main.on_drop(cx.listener(move |app, paths: &ExternalPaths, window, cx| {
                app.send_paths(id.clone(), paths.paths().to_vec(), window, cx)
            }));
        }
        main = main.child(div().w_full().max_w(px(1100.)).child(page));

        h_flex()
            .id("window-root")
            // A plain click anywhere clears the text selection. gpui-base
            // only does this while its mouse-up handler keeps seeing the
            // release, which inputs and buttons stop; after clicking one,
            // a selection would otherwise stay until the next drag.
            // A click that no focusable element took (empty space, text)
            // moves the keyboard focus away, so a switch or input clicked
            // earlier stops looking selected. Focusable elements focus
            // themselves first and mark the event (prevent_default).
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                if !window.default_prevented() {
                    window.blur(cx);
                }
            })
            .capture_any_mouse_down(|event, window, cx| {
                if event.button == MouseButton::Left
                    && event.click_count == 1
                    && !event.modifiers.shift
                {
                    TextSelection::clear(window, cx);
                }
            })
            .size_full()
            .bg(p.bg)
            .text_color(p.ink)
            .text_size(px(13.))
            .child(self.render_sidebar(cx))
            .child(main)
            // Right click: Copy, for the text selected when the menu opens
            // (the click on the item itself clears the selection).
            .context_menu(|menu, window, cx| {
                let selected = TextSelection::selected_text(window, cx).trim().to_owned();
                let item = PopupMenuItem::new(s::copy()).disabled(selected.is_empty());
                menu.item(item.on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(selected.clone()));
                }))
            })
    }
}

/// Ctrl+C (Cmd+C on macOS) copies the text selected in the window,
/// whichever element has the keyboard focus. gpui-base binds the shortcut
/// on its root, but a focused input earlier in the dispatch path takes the
/// copy itself (even with nothing selected in it), so the root never saw
/// it. Intercepting runs before any of that; with no window selection the
/// keystroke goes on as usual, so copying inside an input still works.
pub fn install_copy_shortcut(cx: &mut gpui_kit::App) {
    cx.intercept_keystrokes(|event, window, cx| {
        let k = &event.keystroke;
        let m = &k.modifiers;
        if k.key != "c" || !m.secondary(cx) || m.shift || m.alt {
            return;
        }
        let selected = TextSelection::selected_text(window, cx);
        let selected = selected.trim();
        if selected.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
        cx.stop_propagation();
    })
    .detach();
}

/// Starts Windows' installer, which opens this app again when it ends.
fn run_installer(update: &UpdateReady) -> Result<(), String> {
    let dirs = AppDirs::from_env().map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let args = [crate::UPDATED_TO, update.version.as_str()];
    update::start_installer(update, &dirs, (&exe, &args)).map_err(|e| e.to_string())
}

/// Applies the `theme` setting: `light` or `dark` force that scheme,
/// anything else follows the operating system.
fn apply_theme(choice: &str, window: &mut Window, cx: &mut gpui_kit::App) {
    match choice {
        "light" => Theme::change(ThemeMode::Light, Some(window), cx),
        "dark" => Theme::change(ThemeMode::Dark, Some(window), cx),
        _ => Theme::sync_system_appearance(Some(window), cx),
    }
}

// ---------- building blocks ----------

/// Figures that keep their width while they count.
fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// A one-colour glyph from `style::icon`.
fn glyph(path: &'static str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

/// The mark: an ink G whose bar ends in a yellow block.
fn mark(size: f32, p: &Palette) -> Div {
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .child(glyph(style::icon::MARK_G, size, p.ink).absolute())
        .child(glyph(style::icon::MARK_BLOCK, size, p.signal).absolute())
}

/// Up (sent: away from you) or down (received: brought to you), over a
/// yellow block.
fn dir_glyph(direction: Direction, size: f32, ink: Hsla, p: &Palette) -> Div {
    let arrow = match direction {
        Direction::Send => style::icon::DIR_UP,
        Direction::Receive => style::icon::DIR_DOWN,
    };
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .child(glyph(style::icon::DIR_BLOCK, size, p.signal).absolute())
        .child(glyph(arrow, size, ink).absolute())
}

/// A text button in the danger colour (removing, deleting).
fn danger_ghost(p: &Palette, cx: &mut gpui_kit::App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(gpui_kit::transparent_black())
        .foreground(p.danger)
        .hover(p.danger.opacity(0.1))
        .active(p.danger.opacity(0.18))
        .shadow(false)
}

fn small_label(text: &'static str, p: &Palette) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.ink_3)
        .child(self::text(text))
}

/// A clickable row in the sidebar.
fn nav_row(id: SharedString, selected: bool, p: &Palette) -> Stateful<Div> {
    let (surface, line) = (p.surface, p.line);
    h_flex()
        .id(id)
        .gap(px(8.))
        .px(px(6.))
        .py(px(5.))
        .rounded(px(6.))
        .cursor_pointer()
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .when(selected, |d| d.bg(surface).border_color(line))
        .hover(move |d| d.bg(surface))
}

/// A message of the service, as shown to the user.
fn shown(msg: &str) -> String {
    lang::message(msg).into_owned()
}

/// A text field. gpui-component has no Spanish, so in Spanish its right-click
/// menu is replaced with the same one, translated.
fn field(state: &Entity<InputState>) -> Input {
    let input = Input::new(state);
    if lang::current() == Lang::En {
        return input;
    }
    input.context_menu(|menu, _, _| {
        menu.menu(s::cut(), Box::new(edit::Cut))
            .menu(s::copy(), Box::new(edit::Copy))
            .menu(s::paste(), Box::new(edit::Paste))
            .separator()
            .menu(s::select_all(), Box::new(edit::SelectAll))
    })
}

fn page_title(title: &str, p: &Palette) -> Div {
    div()
        .min_w_0()
        .font_family(style::FONT_SEMIWIDE)
        .text_size(px(20.))
        .line_height(px(26.))
        .text_color(p.ink)
        .child(selectable("page-title", title.to_owned()))
}

/// Filled when online, a ring when not: never told by colour alone.
fn online_dot(online: bool, p: &Palette) -> Div {
    let dot = div().size(px(8.)).flex_shrink_0().rounded_full();
    if online {
        dot.bg(p.online)
    } else {
        dot.border(px(1.5)).border_color(p.ink_3)
    }
}

/// A question about something that can't be undone: what happens, the way
/// out, and the button that does it.
fn question(title: String, what: String, keep: Button, go: Button, p: &Palette) -> Div {
    wrapping_row(
        v_flex()
            .gap(px(2.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(selectable("question-title", title)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.ink_2)
                    .child(selectable("question-text", what)),
            ),
        [h_flex().gap(px(6.)).child(keep).child(
            // White on red reads the same on both themes.
            go.danger()
                .bg(gpui_kit::rgb(0xC0262C))
                .text_color(gpui_kit::white()),
        )],
    )
    .flex_none()
    .w_full()
}

/// What a relay is, for someone who never heard of one: both routes drawn,
/// then what it means for speed and privacy.
fn relay_help(id: &str, peer: &str, p: &Palette) -> Div {
    let ink = p.ink;
    let link = |icon: &'static str| {
        svg()
            .path(icon)
            .w(px(34.))
            .h(px(13.))
            .flex_shrink_0()
            .text_color(ink)
    };
    let route = |label: &'static str, stops: Vec<String>, icon: &'static str| {
        let mut row = h_flex().flex_wrap().gap(px(8.)).child(
            div()
                .w(px(110.))
                .flex_shrink_0()
                .text_color(p.ink_2)
                .child(label),
        );
        for (i, stop) in stops.into_iter().enumerate() {
            row = row
                .when(i > 0, |r| r.child(link(icon)))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(stop));
        }
        row
    };
    v_flex()
        .gap(px(8.))
        .mt(px(6.))
        .pt(px(10.))
        .border_t_1()
        .border_color(p.signal)
        .text_size(px(12.))
        .child(route(
            s::route_direct(),
            vec![s::you().to_owned(), peer.to_owned()],
            style::icon::LINK_DIRECT,
        ))
        .child(route(
            s::route_relay(),
            vec![s::you().to_owned(), s::server().to_owned(), peer.to_owned()],
            style::icon::LINK_RELAY,
        ))
        .children(
            s::relay_help_text()
                .into_iter()
                .enumerate()
                .map(|(i, para)| div().child(selectable(format!("relay-help-{i}-{id}"), para))),
        )
}

/// Whether cancelling `t` deletes data that already arrived.
fn loses_data(t: &TransferInfo) -> bool {
    t.done_bytes > 0
        && !matches!(
            t.status,
            TransferStatus::Preparing | TransferStatus::WaitingAccept
        )
}

/// A figure under its name: "Average" over "45.2 MB/s".
fn figure(id: String, label: &'static str, value: String, p: &Palette) -> Div {
    v_flex()
        .flex_shrink_0()
        .text_size(px(12.))
        .line_height(px(16.))
        .child(
            div()
                .text_color(p.ink_2)
                .child(selectable(format!("{id}-label"), label)),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(p.ink)
                .font_weight(FontWeight::SEMIBOLD)
                .font_features(tabular())
                .child(selectable(id, value)),
        )
}

/// Speed over the last minute, one bar per second, newest on the right.
/// Yellow stays for verified data, so the bars are ink.
fn speed_graph(samples: &[u64], p: &Palette) -> Div {
    const BARS: usize = 60;
    let samples = &samples[samples.len().saturating_sub(BARS)..];
    let top = samples.iter().copied().max().unwrap_or(0).max(1);
    let empty = BARS - samples.len();
    let bars = (0..BARS).map(|i| {
        let value = i.checked_sub(empty).map(|i| samples[i]);
        let height = value.map_or(0., |v| v as f32 / top as f32);
        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .justify_end()
            .child(
                div()
                    .w_full()
                    .h(relative(height))
                    // A second without data still shows, as a line.
                    .when(value.is_some(), |d| d.min_h(px(1.)))
                    .rounded_t(px(1.))
                    .bg(p.ink.opacity(if i + 1 == BARS { 0.75 } else { 0.28 })),
            )
    });
    v_flex()
        .gap(px(4.))
        .child(
            h_flex()
                .h(px(44.))
                .gap(px(2.))
                .items_end()
                .border_b_1()
                .border_color(p.line)
                .children(bars),
        )
        .child(
            h_flex()
                .text_size(px(12.))
                .text_color(p.ink_2)
                .child(text(s::graph_label()))
                .child(div().flex_1())
                .child(selectable("graph-top", s::graph_top(top))),
        )
}

/// The sunken track that holds [`segment`]s: one choice out of a few.
fn segmented(p: &Palette) -> Div {
    h_flex()
        .flex_shrink_0()
        .p(px(3.))
        .gap(px(2.))
        .rounded(px(8.))
        .bg(p.sunken)
}

/// One option of a [`segmented`] choice. Not yellow: that's for actions.
fn segment(
    id: impl Into<ElementId>,
    label: &'static str,
    selected: bool,
    p: &Palette,
    cx: &mut gpui_kit::App,
) -> Button {
    let (surface, ink) = (p.surface, p.ink);
    Button::new(id)
        .label(label)
        .small()
        .custom(
            ButtonCustomVariant::new(cx)
                .color(if selected {
                    surface
                } else {
                    gpui_kit::transparent_black()
                })
                .foreground(if selected { ink } else { p.ink_2 })
                .hover(surface)
                .active(surface)
                .shadow(selected),
        )
        .when(selected, |b| {
            b.bg(surface).font_weight(FontWeight::SEMIBOLD).shadow_sm()
        })
}

/// A numbered step.
fn step(n: usize, title: &'static str, body: AnyElement, p: &Palette) -> Div {
    h_flex()
        .items_start()
        .gap(px(12.))
        .child(
            div()
                .size(px(22.))
                .flex_shrink_0()
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .bg(p.ink)
                .text_color(p.bg)
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(n.to_string()),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text(title)),
                )
                .child(body),
        )
}

fn step_text(content: &'static str, p: &Palette) -> AnyElement {
    div()
        .text_size(px(12.))
        .text_color(p.ink_2)
        .child(text(content))
        .into_any_element()
}

/// One of two ways to go on, as a large button.
fn choice_card(
    id: &'static str,
    title: &'static str,
    what: &'static str,
    selected: bool,
    p: &Palette,
) -> Stateful<Div> {
    v_flex()
        .id(id)
        .tab_index(0)
        .flex_1()
        .min_w(px(220.))
        .gap(px(2.))
        .px(px(14.))
        .py(px(11.))
        .rounded(px(8.))
        .border_2()
        .border_color(if selected { p.ink } else { p.line })
        .bg(p.surface)
        .cursor_pointer()
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(div().text_size(px(12.)).text_color(p.ink_2).child(what))
}

/// A setting: its name, what it does, and its control on the right.
fn setting(
    title: &'static str,
    what: impl Into<SharedString>,
    control: impl IntoElement,
) -> Setting {
    Setting {
        title,
        what: what.into(),
        control: control.into_any_element(),
    }
}

struct Setting {
    title: &'static str,
    what: SharedString,
    control: AnyElement,
}

/// Settings that belong together, on one surface with a line between them.
fn setting_group(items: impl IntoIterator<Item = Setting>, p: &Palette) -> Div {
    let rows = items.into_iter().enumerate().map(|(i, item)| {
        let name = v_flex()
            .gap(px(1.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text(item.title)),
            )
            .when(!item.what.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.ink_2)
                        .child(selectable(format!("what-{}", item.title), item.what)),
                )
            });
        h_flex()
            .min_h(px(52.))
            .px(px(14.))
            .py(px(9.))
            .when(i > 0, |d| d.border_t_1().border_color(p.line))
            .child(wrapping_row(name, [div().child(item.control)]))
    });
    v_flex()
        .rounded(px(8.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .children(rows)
}

/// The upload limit as shown, in MB/s, from the setting in KiB/s. Empty
/// for no limit.
fn limit_from_kib(kib: &str) -> String {
    match kib.trim().parse::<u64>() {
        Ok(k) if k > 0 => {
            let mb = k as f64 * 1024. / 1e6;
            let short = format!("{mb:.2}");
            short.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
        _ => String::new(),
    }
}

/// The setting for a limit typed in MB/s (`12`, `1.5` or `1,5`). `None` if
/// it isn't a number; empty or 0 is no limit.
fn limit_to_kib(typed: &str) -> Option<String> {
    let typed = typed.trim().replace(',', ".");
    if typed.is_empty() {
        return Some("0".into());
    }
    let mb: f64 = typed.parse().ok()?;
    if !(0. ..=1e6).contains(&mb) {
        return None;
    }
    let kib = (mb * 1e6 / 1024.).round() as u64;
    // A tiny limit is still a limit.
    Some(if mb > 0. { kib.max(1) } else { 0 }.to_string())
}

/// Page title, a line under it, and an action on the right.
fn page_head(
    title: &str,
    meta: Option<AnyElement>,
    action: Option<AnyElement>,
    p: &Palette,
) -> impl IntoElement {
    h_flex()
        .gap(px(12.))
        .items_start()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .child(page_title(title, p))
                .children(meta),
        )
        .children(action)
}

/// "Direct" or "Via relay use1-1", with the full relay host on hover.
fn conn_tag(id: &str, c: &ConnInfo, p: &Palette) -> AnyElement {
    let (icon, label, host) = match c.kind {
        ConnKind::Direct => (style::icon::LINK_DIRECT, s::direct().to_owned(), None),
        ConnKind::Relay => (
            style::icon::LINK_RELAY,
            s::via_relay(c.relay.as_deref().map(relay_short_name)),
            c.relay.clone(),
        ),
    };
    let tag = h_flex()
        .id(SharedString::from(format!("conn-{id}")))
        .flex_shrink_0()
        .gap(px(5.))
        .px(px(7.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(p.sunken)
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.ink_2)
        .child(svg().path(icon).w(px(18.)).h(px(7.)).text_color(p.ink_2))
        .child(selectable(format!("conn-label-{id}"), label));
    match host {
        Some(host) => tag
            .tooltip(move |window, cx| Tooltip::new(host.clone()).build(window, cx))
            .into_any_element(),
        None => tag.into_any_element(),
    }
}

/// `use1-1` from `https://use1-1.relay.n0.iroh.link./`.
fn relay_short_name(host: &str) -> &str {
    let host = host.split("://").last().unwrap_or(host);
    host.split(['.', '/', ':']).next().unwrap_or(host)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StripMode {
    /// Blocks are arriving: the next one is in flight.
    Live,
    /// Paused or waiting for the contact: what's verified stays.
    Still,
    /// Reading the files to hash them, not moving data.
    Hashing,
}

/// The progress strip: 40 cells, filled as blocks are verified.
fn strip(percent: f64, mode: StripMode, p: &Palette) -> Div {
    const CELLS: usize = 40;
    let verified = ((percent / 100.0) * CELLS as f64).floor() as usize;
    h_flex()
        .w_full()
        .h(px(10.))
        .gap(px(2.))
        .children((0..CELLS).map(|i| {
            let color = if i < verified {
                match mode {
                    StripMode::Live => p.signal,
                    StripMode::Still => p.signal.opacity(0.45),
                    StripMode::Hashing => p.ink_3,
                }
            } else if i == verified && mode == StripMode::Live {
                p.cell_flight
            } else {
                p.cell_empty
            };
            div().flex_1().h_full().rounded(px(1.5)).bg(color)
        }))
}

/// Text that can be selected with the mouse and copied, identified by
/// where it is written and what it says. For text repeated per row (one
/// call site, several equal texts) use [`selectable`] with the row's id.
#[track_caller]
fn text(content: impl Into<SharedString>) -> SelectableText {
    let content = content.into();
    let at = std::panic::Location::caller();
    selectable(
        format!("text-{}:{}-{content}", at.line(), at.column()),
        content,
    )
}

/// Text the user can select with the mouse and copy (Ctrl+C, Cmd+C).
///
/// Let it wrap rather than cutting it: gpui-base can't select text cut
/// with `.truncate()`, and `.line_clamp(1)` cuts it without an ellipsis.
fn selectable(id: impl Into<SharedString>, text: impl Into<SharedString>) -> SelectableText {
    SelectableText::new(id.into(), text)
}

/// A row of wrapping text (a transfer's name, the drop hint) followed by
/// fixed-width columns (amount, status, buttons). When the text would get
/// less than [`NAME_MIN_W`], the columns move to a line of their own below
/// it, and they wrap among themselves if even that line is too narrow.
/// Without this a narrow window squeezes the text to one letter per line.
fn wrapping_row(name: Div, columns: impl IntoIterator<Item = Div>) -> Div {
    h_flex()
        .flex_1()
        .min_w_0()
        .flex_wrap()
        .gap_x(px(14.))
        .gap_y(px(6.))
        .child(
            name.flex_grow_1()
                .flex_shrink_1()
                .flex_basis(px(NAME_MIN_W))
                .min_w_0(),
        )
        .child(h_flex().flex_wrap().gap(px(14.)).children(columns))
}

/// The narrowest a transfer's name gets before the columns beside it wrap.
const NAME_MIN_W: f32 = 180.;

/// An amount set wide, with its unit (and the total) small beside it.
fn amount(id: &str, big: String, small: String, p: &Palette) -> Div {
    h_flex()
        .justify_end()
        .items_baseline()
        .gap(px(4.))
        .whitespace_nowrap()
        .child(
            div()
                .font_family(style::FONT_WIDE)
                .text_size(px(15.))
                .text_color(p.ink)
                .font_features(tabular())
                .child(selectable(format!("amount-{id}"), big)),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.ink_3)
                .font_features(tabular())
                .child(selectable(format!("unit-{id}"), small)),
        )
}

/// `("1.1", "of 3.2 GB")` for progress, `("3.2", "GB")` for a size: both
/// numbers in the total's unit.
fn amount_parts(done: Option<u64>, total: u64) -> (String, String) {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut scale = 1.0;
    let mut unit = 0;
    while total as f64 / scale >= 1000.0 && unit < UNITS.len() - 1 {
        scale *= 1000.0;
        unit += 1;
    }
    let fmt = |n: u64| {
        if unit == 0 {
            n.to_string()
        } else {
            format!("{:.1}", n as f64 / scale)
        }
    };
    match done {
        Some(done) => (fmt(done), s::of_total(&fmt(total), UNITS[unit])),
        None => (fmt(total), UNITS[unit].to_owned()),
    }
}

/// Selects the first location that still exists in the file manager, or
/// opens `fallback` (the destination folder); says so if neither is there.
fn reveal(
    locations: &[String],
    fallback: Option<&str>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let existing = |p: &str| {
        // Explorer can't select a `\\?\` path.
        let p = PathBuf::from(p.strip_prefix(r"\\?\").unwrap_or(p));
        p.exists().then_some(p)
    };
    if let Some(path) = locations.iter().find_map(|l| existing(l)) {
        tracing::info!("showing a transfer's files in the file manager");
        cx.reveal_path(&path);
    } else if let Some(dir) = fallback.and_then(existing) {
        cx.open_with_system(&dir);
    } else {
        window.push_notification(Notification::warning(s::not_found()), cx);
    }
}

fn local_time(secs: i64) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(secs, 0).single()
}

fn day_label(day: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    if day == today {
        s::today().to_owned()
    } else if today.pred_opt() == Some(day) {
        s::yesterday().to_owned()
    } else if day.year() == today.year() {
        s::day(day, false)
    } else {
        s::day(day, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_limit_in_megabytes() {
        assert_eq!(limit_to_kib("12").as_deref(), Some("11719"));
        assert_eq!(limit_from_kib("11719"), "12");
        assert_eq!(limit_from_kib(&limit_to_kib("1,5").unwrap()), "1.5");
        assert_eq!(limit_to_kib("0.0001").as_deref(), Some("1"));
        for none in ["", "0", " "] {
            assert_eq!(limit_to_kib(none).as_deref(), Some("0"));
        }
        assert_eq!(limit_from_kib("0"), "");
        assert_eq!(limit_from_kib(""), "");
        for bad in ["fast", "-1", "NaN", "inf"] {
            assert_eq!(limit_to_kib(bad), None, "{bad}");
        }
    }

    #[test]
    fn amounts_use_the_total_unit() {
        assert_eq!(
            amount_parts(Some(1_100_000_000), 3_200_000_000),
            ("1.1".into(), "of 3.2 GB".into())
        );
        assert_eq!(
            amount_parts(Some(900_000), 3_200_000_000),
            ("0.0".into(), "of 3.2 GB".into())
        );
        assert_eq!(
            amount_parts(None, 860_000_000),
            ("860.0".into(), "MB".into())
        );
        assert_eq!(amount_parts(None, 512), ("512".into(), "B".into()));
    }

    #[test]
    fn relay_names() {
        assert_eq!(
            relay_short_name("https://use1-1.relay.n0.iroh-canary.iroh.link./"),
            "use1-1"
        );
        assert_eq!(relay_short_name("euc1-1.relay.n0.iroh.link"), "euc1-1");
    }

    #[test]
    fn day_labels() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
        assert_eq!(day_label(today, today), s::today());
        assert_eq!(day_label(today.pred_opt().unwrap(), today), s::yesterday());
        let earlier = chrono::NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        assert_eq!(day_label(earlier, today), "10 November");
        let last_year = chrono::NaiveDate::from_ymd_opt(2025, 3, 4).unwrap();
        assert_eq!(day_label(last_year, today), "4 March 2025");
    }
}
