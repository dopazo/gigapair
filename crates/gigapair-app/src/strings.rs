//! User-facing text of the app, kept in one place for later translation.

use gigapair_core::types::{Direction, format_bytes, format_duration};

pub const APP_NAME: &str = "Gigapair";
pub const CONTACTS: &str = "Contacts";
pub const ADD_CONTACT: &str = "Add contact";
pub const HISTORY: &str = "History";
pub const SETTINGS: &str = "Settings";
pub const NO_CONTACTS: &str = "No contacts yet. Pair with another device to start.";
pub const ONLINE: &str = "Online";
pub const OFFLINE: &str = "Offline";
pub const KEEPING_AWAKE: &str = "Preventing sleep";
pub const CONNECTING_SERVICE: &str = "Connecting to the Gigapair service…";
pub const SELECT_CONTACT: &str = "Select a contact to send files, or add one.";

pub const CHOOSE_FILES: &str = "Choose files…";
pub const CHOOSE_FOLDER: &str = "Choose folder…";
pub const AUTO_ACCEPT_LABEL: &str = "Accept its transfers automatically";
pub const RENAME: &str = "Rename…";
pub const REMOVE: &str = "Remove contact…";
pub const REMOVE_CONFIRM: &str = "Remove contact";

pub const ACCEPT: &str = "Accept";
pub const ACCEPT_TO: &str = "Accept to…";
pub const REJECT: &str = "Reject";
pub const PAUSE: &str = "Pause";
pub const RESUME: &str = "Resume";
pub const CANCEL: &str = "Cancel";
pub const RETRY: &str = "Try again";
pub const SHOW_IN_FOLDER: &str = "Show in folder";
pub const CLEAR_HISTORY: &str = "Clear history";
pub const CLEAR_HISTORY_CONFIRM: &str = "Click again to clear";
pub const HISTORY_CLEARED: &str = "History cleared. Received files stay where they are.";
pub const SEARCH_HISTORY: &str = "Search by name or contact";
pub const FILTER_ALL: &str = "All";
pub const FILTER_SENT: &str = "Sent";
pub const FILTER_RECEIVED: &str = "Received";
pub const FILTER_PROBLEMS: &str = "Only problems";
pub const NO_MATCHES: &str = "No transfers match these filters.";
pub const CLEAR_FILTERS: &str = "Clear filters";
pub const SHOW_MORE: &str = "Show older";
pub const DETAILS: &str = "Details";
pub const HIDE_DETAILS: &str = "Hide";
pub const LOADING: &str = "Loading…";
pub const REMOVE_FROM_HISTORY: &str = "Remove from history";
pub const REMOVED_FROM_HISTORY: &str =
    "Removed from the history. Received files stay where they are.";
pub const ON_THIS_DEVICE: &str = "On this device";
pub const NOT_ON_DEVICE: &str = "Nothing from this transfer was saved on this device.";
pub const NOT_FOUND: &str =
    "The files are no longer where Gigapair left them: they were moved, renamed or deleted.";
pub const RECENT: &str = "Recent";
pub const SEE_ALL: &str = "See all in history";
pub const SAVED: &str = "Saved";
pub const SETTINGS_SHORTCUTS: &str = "Keyboard shortcuts";
pub const NO_HISTORY: &str = "No finished transfers yet.";
pub const DIRECT: &str = "Direct";
pub const RELAY_SLOWER: &str =
    "Connected through a relay; this can be slower than a direct connection.";
pub const DISMISS: &str = "Got it";

pub const CREATE_CODE: &str = "Create a new code";
pub const NEW_CODE: &str = "New code";
pub const COPY: &str = "Copy";
pub const COPIED: &str = "Code copied";
pub const CODE_PLACEHOLDER: &str = "gp1-…";
pub const CONNECT: &str = "Connect";
pub const CONFIRM_TITLE: &str = "Confirm the pairing";
pub const CONFIRM_TEXT: &str = "Both devices must show the same four words. If they differ, reject: someone may have changed the code.";
pub const NAME_PLACEHOLDER: &str = "Contact name";
pub const WORDS_MATCH: &str = "Words match, pair";

pub const SETTINGS_DOWNLOADS: &str = "Download folder";
pub const CHANGE: &str = "Change…";
pub const SETTINGS_DEVICE: &str = "Device name";
pub const SAVE: &str = "Save";
pub const SETTINGS_KEEP_AWAKE: &str = "Keep the computer awake";
pub const SETTINGS_NOTIFICATIONS: &str = "Desktop notifications";
pub const SETTINGS_START_LOGIN: &str = "Start with the computer";
pub const SETTINGS_DIRECT_ONLY: &str = "Direct connections only";
pub const SETTINGS_DIRECT_ONLY_NOTE: &str = "Your files never go through a relay: if no direct connection can be made, the transfer waits. Relays are still used to find your contacts and set up the connection.";
pub const RELAY_INFO_TITLE: &str = "What is a relay, and is it private?";
/// Paragraphs of the relay explanation in the settings.
pub const RELAY_INFO: [&str; 4] = [
    "A relay is a server that helps two devices find each other and, when they cannot connect directly (for example because of the router or firewall), forwards their traffic between them.",
    "By default Gigapair uses the public relays run by n0, the makers of iroh. They are shared third-party servers, not run by you or your contact.",
    "Your files are end-to-end encrypted, so a relay cannot read them. It can see both devices' IP addresses, when you connect and roughly how much data moves. n0 advises against sending sensitive data through public relays.",
    "For confidential material, turn on \"Direct connections only\" or run your own relay and enter its URL below. With direct only, file contents never go through a relay; small encrypted control messages used to set up the connection still can.",
];
pub const SETTINGS_DISCOVERY: &str = "Let contacts find me after network changes";
pub const SETTINGS_RELAY: &str = "Custom relay";
pub const SETTINGS_LIMIT: &str = "Upload limit";
pub const SETTINGS_VERIFY_ON_DISK: &str = "Check received files again on disk";
pub const SETTINGS_VERIFY_ON_DISK_NOTE: &str = "Every block and the whole file are always checked as they arrive. This also catches errors made while writing to a failing disk, but takes longer: a 100 GB file is read once more.";
pub const SETTINGS_CONGESTION_LOCAL: &str = "Sending pace on the same network";
pub const SETTINGS_CONGESTION_INTERNET: &str = "Sending pace over the internet";
pub const CONGESTION_CUBIC: &str = "Cubic";
pub const CONGESTION_BBR: &str = "BBR";
pub const SETTINGS_CONGESTION_NOTE: &str = "The pace (congestion control) applies to what this device sends; Gigapair detects which network each connection uses. Cubic slows down whenever packets are lost; BBR paces by the measured speed instead.";
pub const SETTINGS_NODE: &str = "This device's ID";
pub const CHECK_UPDATES: &str = "Check for updates";
pub const UPDATES_NOTE: &str = "Asks GitHub for the list of Gigapair releases, only when you click. Nothing about you or your transfers is sent, and nothing is downloaded or installed.";
pub const UP_TO_DATE: &str = "You have the latest version.";
pub const OPEN_RELEASE: &str = "Open the release page";

pub const MANAGE_CONTACT: &str = "Manage contact";
pub const AUTO_ACCEPT_ON: &str = "Accepts its transfers automatically";
pub const COPY_ID: &str = "Copy device ID";
pub const ID_COPIED: &str = "Device ID copied";
pub const KEEP_CONTACT: &str = "Keep contact";
pub const REMOVE_TEXT: &str = "Transfers in progress with it are cancelled. To send files again, you both have to pair again.";
pub const CANCEL_TITLE: &str = "Cancel this transfer?";
pub const CANCEL_CONFIRM: &str = "Cancel transfer";
pub const KEEP_GOING: &str = "Keep going";
pub const SEND_AGAIN: &str = "Send again";
pub const SPEED_NOW: &str = "Now";
pub const SPEED_AVERAGE: &str = "Average";
pub const SPEED_PEAK: &str = "Peak";
pub const TIME_MOVING: &str = "Time transferring";
pub const GRAPH_LABEL: &str = "Last minute";
pub const ESTIMATING: &str = "Starting…";
pub const NO_DATA: &str = "No data arriving";
pub const CHECKED: &str = "Checked";
pub const SIZE: &str = "Size";
pub const DROP_TITLE: &str = "Drop files or folders to send";
pub const PAIR_TITLE: &str = "Pair a device";
pub const PAIR_INTRO: &str = "You do this once per device. After that, sending is a single drop.";
pub const PAIR_START: &str = "Start here";
pub const PAIR_START_TEXT: &str = "Get a code to send to the other device";
pub const PAIR_HAVE: &str = "I have a code";
pub const PAIR_HAVE_TEXT: &str = "The other device already gave me one";
pub const PAIR_BOTH: &str = "Gigapair must be installed and open on both devices.";
pub const STEP_COPY: &str = "Copy this code";
pub const STEP_PASTE: &str = "Paste it on the other device";
pub const STEP_PASTE_TEXT: &str = "Send it by chat or email, or as a photo of the QR. There, open Gigapair, choose Add contact and then I have a code.";
pub const STEP_WORDS: &str = "Check that both show the same four words";
pub const STEP_WORDS_TEXT: &str = "They appear here as soon as the other device uses the code.";
pub const STEP_PASTE_HERE: &str = "Paste the code";
pub const STEP_WORDS_HERE: &str = "They appear here when the devices connect.";
pub const COPY_CODE: &str = "Copy code";
pub const CODE_EXPIRED: &str = "This code expired.";
pub const TAB_GENERAL: &str = "General";
pub const TAB_NETWORK: &str = "Network";
pub const TAB_ADVANCED: &str = "Advanced";
pub const TAB_ABOUT: &str = "About";
pub const SETTINGS_DEVICE_TEXT: &str = "What your contacts see";
pub const SETTINGS_KEEP_AWAKE_TEXT: &str = "Only while something is transferring";
pub const SETTINGS_NOTIFICATIONS_TEXT: &str = "Requests, and finished or failed transfers";
pub const SETTINGS_START_LOGIN_TEXT: &str =
    "The background service starts at login, so transfers resume and contacts can reach you";
pub const SETTINGS_CLOSE_TO_TRAY_TEXT: &str = "When the window is closed. Quit from the tray icon.";
pub const SETTINGS_LIMIT_TEXT: &str = "Leave it empty for no limit";
pub const NO_LIMIT: &str = "No limit";
pub const BAD_LIMIT: &str = "Type the upload limit as a number of MB per second, for example 12 or 1.5. Leave it empty for no limit.";
pub const SETTINGS_DISCOVERY_TEXT: &str = "Publishes only the address of your relay";
pub const SETTINGS_RELAY_TEXT: &str = "Leave it empty for the public n0 relays";
pub const SETTINGS_CONGESTION_LOCAL_TEXT: &str =
    "Cubic suits a good local network. Try BBR if your Wi-Fi loses packets.";
pub const SETTINGS_CONGESTION_INTERNET_TEXT: &str =
    "BBR suits long distances and connections that lose packets";
pub const RESTART_TITLE: &str = "Restart the service to apply your changes";
pub const RESTART_TEXT: &str = "Transfers pause for a few seconds and continue on their own.";
pub const RESTART_NOW: &str = "Restart now";
pub const NOT_DIRECT_SHORT: &str = "No direct connection";
pub const NOT_SENDING: &str = "Waiting for you";
pub const RELAY_KEEPS_TRYING: &str = "Nothing is being sent yet. Gigapair keeps trying and starts on its own if a direct connection appears.";
pub const RELAY_LOOK_AGAIN: &str = "Try direct again";
pub const RELAY_ANYWAY: &str = "Continue through the relay";
pub const RELAY_HELP: &str = "What is a relay?";
pub const RELAY_HELP_HIDE: &str = "Hide explanation";
pub const ROUTE_DIRECT: &str = "Direct (ideal)";
pub const ROUTE_RELAY: &str = "Through a relay";
pub const YOU: &str = "You";
pub const SERVER: &str = "Server on the internet";
/// The short explanation of a relay, next to the question about using one.
/// Settings → Network has the long one (`RELAY_INFO`).
pub const RELAY_HELP_TEXT: [&str; 3] = [
    "A relay is a server that passes the data along when two devices can't reach each other, for example because of a router or a firewall.",
    "It is usually slower: your files take a detour, and by default the server is a public one shared with other people. You can set your own in Settings, Network.",
    "It is private: your files are encrypted from end to end, so the server can't open them. It can see both devices' internet addresses, when you send and roughly how much.",
];
pub const RELAY_IN_USE: &str = "Going through a relay, which is usually slower than a direct connection. It switches to direct on its own if it can.";
pub const SETTINGS_ASK_RELAY: &str = "Ask before using a relay";
pub const SETTINGS_ASK_RELAY_TEXT: &str = "When you send and no direct connection can be made, the transfer waits for your answer. Turn it off to go through the relay without asking.";
pub fn version_line(version: &str) -> String {
    format!("Gigapair {version}")
}

pub fn update_available(version: &str, prerelease: bool) -> String {
    let kind = if prerelease { " (pre-release)" } else { "" };
    format!(
        "Gigapair {version}{kind} is available. Download it and install it over this version: your contacts, settings and history are kept."
    )
}

pub const SETTINGS_LOGS: &str = "Logs folder";
pub const LOGS_NOTE: &str = "Logs of the service and the app, one file per day, the last 7 days. They stay on this computer and contain no keys or pairing codes; attach them when reporting a problem.";
pub const SETTINGS_RESET: &str = "Delete this device's data";
pub const RESET_NOTE: &str = "Deletes your contacts, this device's identity, the transfer history, the settings and the logs, and Gigapair stops starting at login. Transfers in progress are cancelled. Your contacts aren't told anything: to them this device just appears offline. Received files are kept. Use it to start over, or before uninstalling to leave nothing behind; to use Gigapair again, every contact must pair again. The app closes when it's done.";
pub const RESET: &str = "Delete data…";
pub const RESET_CONFIRM: &str = "Click again to delete everything";
pub const RESETTING: &str = "Deleting…";

pub fn incoming_request(name: &str, label: &str, bytes: u64) -> String {
    format!("{name} wants to send you {label} ({})", format_bytes(bytes))
}

pub fn paired(name: &str) -> String {
    format!("Paired with {name}")
}

pub fn pair_request(name: &str) -> String {
    format!("{name} used your pairing code")
}

pub fn expires_in(secs: i64) -> String {
    format!("Expires in {}:{:02}", secs / 60, secs % 60)
}

pub fn sent_warnings(n: usize) -> String {
    format!("{n} item(s) skipped (symlinks or unreadable); see the service log")
}

pub const SETTINGS_CLOSE_TO_TRAY: &str = "Keep Gigapair in the tray";
pub const TRAY_OPEN: &str = "Open Gigapair";
pub const TRAY_QUIT: &str = "Quit Gigapair";
pub const TRAY_IDLE: &str = "No active transfers";
pub const TRAY_DISCONNECTED: &str = "Connecting to the service…";
pub const TRAY_PAUSED: &str = "paused";

pub fn tray_transfers(n: usize, percent: u32) -> String {
    if n == 1 {
        format!("1 transfer, {percent}%")
    } else {
        format!("{n} transfers, {percent}%")
    }
}

pub fn tray_requests(n: usize) -> String {
    if n == 1 {
        "1 request waiting".into()
    } else {
        format!("{n} requests waiting")
    }
}
pub const OPEN: &str = "Open";

pub const WANTS_TO_SEND: &str = "wants to send you";
pub const HISTORY_META: &str = "Finished transfers with every contact, newest first";
pub const TODAY: &str = "Today";
pub const YESTERDAY: &str = "Yesterday";
pub const COMPLETED: &str = "Completed";
pub const REJECTED_BY_YOU: &str = "Rejected by you";
pub const SETTINGS_APPEARANCE: &str = "Appearance";
pub const THEME_SYSTEM: &str = "System";
pub const THEME_LIGHT: &str = "Light";
pub const THEME_DARK: &str = "Dark";

pub fn drop_hint(name: &str) -> String {
    format!("Anywhere on this page works. They go to {name}.")
}

pub fn sending_to(name: &str) -> String {
    format!("Sending to {name}")
}

pub fn receiving_from(name: &str) -> String {
    format!("Receiving from {name}")
}

pub fn files(n: u64) -> String {
    if n == 1 {
        "1 file".into()
    } else {
        format!("{n} files")
    }
}

pub fn sent_to(name: &str, files_count: u64) -> String {
    format!("to {name}, {}", files(files_count))
}

pub fn received_from(name: &str, files_count: u64) -> String {
    format!("from {name}, {}", files(files_count))
}

pub fn time_left(eta: &str) -> String {
    format!("{eta} left")
}

pub fn of_total(total: &str, unit: &str) -> String {
    format!("of {total} {unit}")
}

pub fn via_relay(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("Via relay {name}"),
        None => "Via relay".into(),
    }
}

pub fn failed_at(percent: f64) -> String {
    format!("Failed at {percent}%")
}

pub fn cancelled_at(percent: f64) -> String {
    format!("Cancelled at {percent}%")
}

pub fn rejected_by(name: &str) -> String {
    format!("Rejected by {name}")
}

/// A shortcut as written on this system: `Ctrl+O`, or `⌘O` on macOS.
pub fn key(k: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{k}")
    } else {
        format!("Ctrl+{k}")
    }
}

/// `Ctrl+Shift+O`, or `⇧⌘O` on macOS.
pub fn key_shift(k: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⇧⌘{k}")
    } else {
        format!("Ctrl+Shift+{k}")
    }
}

/// The shortcut list in the settings: keys, then what they do.
pub fn shortcuts() -> Vec<(String, &'static str)> {
    vec![
        (key("O"), "Send files to the open contact"),
        (key_shift("O"), "Send a folder to the open contact"),
        (format!("{} … {}", key("1"), key("9")), "Open a contact"),
        (key("N"), "Add a contact"),
        (key("F"), "Search the history"),
        (key(","), "Settings"),
        (
            "Enter".to_owned(),
            "Save or confirm the field you are typing in",
        ),
        ("Esc".to_owned(), "Cancel renaming, or close a question"),
    ]
}

pub fn no_transfers_hint(name: &str) -> String {
    format!(
        "Nothing on the way to or from {name}. You can also press {} to choose files.",
        key("O")
    )
}

pub fn offline_hint(name: &str) -> String {
    format!(
        "{name} is offline. What you send waits in the queue and starts on its own when {name} is back."
    )
}

pub fn renamed(name: &str) -> String {
    format!("Renamed to {name}")
}

pub fn contact_removed(name: &str) -> String {
    format!("{name} was removed from your contacts")
}

pub fn file_count_title(n: u64) -> String {
    format!("Files ({n})")
}

pub fn more_files(n: u64) -> String {
    format!("… and {n} more")
}

/// When a finished transfer started and ended, and how long it took.
pub fn timing(started: &str, finished: &str, took: &str) -> String {
    format!("Started {started}, finished {finished} ({took}, including any wait for an answer)")
}

/// Under a contact in the sidebar while data moves: `Sending, 1m 03s left`.
pub fn moving_line(direction: Direction, rest: &str) -> String {
    match direction {
        Direction::Send => format!("Sending, {rest}"),
        Direction::Receive => format!("Receiving, {rest}"),
    }
}

/// What cancelling throws away.
pub fn cancel_text(direction: Direction, name: &str, done: u64) -> String {
    let done = format_bytes(done);
    match direction {
        Direction::Send => format!("The {done} already sent will be deleted from {name}."),
        Direction::Receive => {
            format!("The {done} already received will be deleted from this device.")
        }
    }
}

pub fn no_direct(name: &str) -> String {
    format!("No direct connection to {name}")
}

pub fn remove_title(name: &str) -> String {
    format!("Remove {name}?")
}

pub fn average_speed(bps: u64) -> String {
    format!("{}/s on average", format_bytes(bps))
}

/// The scale of the speed graph.
pub fn graph_top(bps: u64) -> String {
    format!("Up to {}/s", format_bytes(bps))
}

/// Like `format_duration`, down to tenths for very short transfers.
pub fn short_time(ms: u64) -> String {
    if ms < 10_000 {
        format!("{:.1}s", ms as f64 / 1000.)
    } else {
        format_duration(ms / 1000)
    }
}

/// An error message as a sentence: starts with a capital.
pub fn sentence(msg: &str) -> String {
    let mut chars = msg.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
