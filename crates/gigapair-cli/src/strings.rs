//! User-facing text of the CLI, kept in one place for later translation.

use gigapair_core::api::{StatusInfo, relay_advice};
use gigapair_core::types::{TransferInfo, TransferStats, format_bytes, format_duration, short_id};

pub const NO_REQUESTS: &str = "No incoming transfers waiting for an answer.";
pub const ACCEPT_HINT: &str =
    "Accept with `gigapair accept <id> [--to <folder>]` or reject with `gigapair reject <id>`.";
pub const ACCEPTED: &str = "Accepted";
pub const REJECTED: &str = "Rejected";
pub const HISTORY_CLEARED: &str = "History cleared.";
pub const NO_HISTORY: &str = "No finished transfers yet.";
pub const HISTORY_REMOVED: &str = "Removed from the history. The files were not touched.";
pub const LOCATIONS: &str = "On this device:";
pub const NO_LOCATIONS: &str = "On this device: nothing yet";
pub const FILES: &str = "Files:";

pub fn more_files(n: u64) -> String {
    format!("  … and {n} more")
}
pub const NO_ACTIVE: &str = "No active transfers.";
pub const NO_CONTACTS: &str = "No contacts yet. Run `gigapair pair` here, or `gigapair pair <code>` with the other device's code.";
pub const SENDING_AGAIN: &str = "Sending again as transfer";
pub const SERVICE_STARTED: &str = "Started the Gigapair service in the background.";
pub const SERVICE_STOPPED: &str =
    "The Gigapair service stopped; the transfer resumes when it starts again.";
pub const DETACH_HINT: &str =
    "Press Ctrl+C to stop watching; the transfer keeps going in the background.";
pub const WATCH_HINT: &str = "Refreshing. Press Ctrl+C to stop watching.";
pub const UNSET: &str = "(not set)";
pub const SAVED: &str = "Saved";
pub const RENAMED: &str = "Renamed to";
pub const REMOVED: &str = "Removed";
pub const CONNECTING: &str = "Connecting to the other device…";
pub const FINGERPRINT_INTRO: &str = "Both devices now show these four words:";
pub const FINGERPRINT_QUESTION: &str = "Does the other device show the same words? [y/N] ";
pub const NEED_TTY_OR_YES: &str =
    "can't ask for confirmation without a terminal; pass --yes after checking the words";
pub const PAIR_CANCELLED: &str = "Pairing cancelled.";
pub const PAIR_CODE_INTRO: &str = "Paste this code on the other device (`gigapair pair <code>` or \"Add contact\" in the app).\nIt works once and expires in 10 minutes.";
pub const PAIR_WAITING: &str = "Waiting for the other device…";
pub const CODE_EXPIRED: &str = "the pairing code expired; run `gigapair pair` again";
pub const NO_DAEMON_EXE: &str =
    "gigapaird was not found next to gigapair; build the workspace with `cargo build`";
pub const INSTALL_FAILED: &str = "could not install the service";
pub const ALREADY_RUNNING: &str = "The service is already running.";
pub const STARTED: &str = "The service is running.";
pub const START_TIMEOUT: &str = "the service did not start; check the log folder";
pub const NOT_RUNNING: &str = "The service is not running.";
pub const STOPPED: &str = "The service was stopped.";

pub fn service_restarted(from: &str, to: &str) -> String {
    format!(
        "Restarted the Gigapair service: it was still running v{from} from before an update; now v{to}."
    )
}

pub fn name_question(default: &str) -> String {
    format!("Name for this contact [{default}]: ")
}

pub fn paired_with(name: &str) -> String {
    format!("Paired with {name}. Send files with `gigapair send \"{name}\" <files>`.")
}

pub fn connected_to(name: &str) -> String {
    format!("Connected to {name}.")
}

pub fn pair_request_from(name: &str) -> String {
    format!("{name} used the code.")
}

pub fn auto_accept_set(contact: &str, on: bool) -> String {
    if on {
        format!("Transfers from {contact} are now accepted automatically.")
    } else {
        format!("Transfers from {contact} now need your approval.")
    }
}

pub fn sending(label: &str, peer: &str, bytes: u64, id: &str) -> String {
    format!("Sending {label} ({}) to {peer} [{id}]", format_bytes(bytes))
}

pub const RESTART_HINT: &str = "Changed settings are waiting for a restart of the service: `gigapair service stop`, then `gigapair service start`. Transfers continue on their own.";
pub const RESTART_NEEDED: &str = "Restart:     needed to apply changed settings (`gigapair service stop`, then `gigapair service start`)";

/// Under a transfer that waits for `gigapair relay`.
pub fn relay_question(t: &TransferInfo) -> String {
    let id = short_id(&t.id);
    let same_network = t.relay_question.as_ref().is_some_and(|c| c.same_network);
    let why = relay_advice(&t.peer_name, same_network);
    format!(
        "No direct connection to {}, so nothing is being sent. {why} It starts on its own if a direct connection appears.\nLook again: `gigapair relay retry {id}`. Send through the relay anyway: `gigapair relay allow {id}`.",
        t.peer_name
    )
}

pub fn relay_answered(label: &str, peer: &str, allow: bool) -> String {
    if allow {
        format!("{label}: sending through the relay if there is no direct connection to {peer}")
    } else {
        format!("{label}: looking for a direct connection to {peer} again")
    }
}

pub fn speeds(st: &TransferStats) -> String {
    format!(
        "avg {}/s, peak {}/s",
        format_bytes(st.avg_bps),
        format_bytes(st.peak_bps)
    )
}

pub fn moving_time(st: &TransferStats) -> String {
    format!(
        "Time transferring: {}",
        format_duration(st.active_ms.div_ceil(1000))
    )
}

pub fn status_header(info: &StatusInfo) -> String {
    let mut lines = vec![
        format!("Device:      {}", info.device_name),
        format!("Node id:     {}", info.node_id),
        format!(
            "Relay:       {}{}",
            info.home_relay.as_deref().unwrap_or("none"),
            if info.direct_only {
                " (direct only)"
            } else {
                ""
            }
        ),
        format!("Downloads:   {}", info.download_dir),
        format!(
            "Keep awake:  {}",
            match (info.keep_awake_enabled, info.keeping_awake) {
                (false, _) => "off",
                (true, true) => "on, preventing sleep now",
                (true, false) => "on",
            }
        ),
    ];
    if info.pending_requests > 0 {
        lines.push(format!(
            "Requests:    {} waiting (`gigapair requests`)",
            info.pending_requests
        ));
    }
    if info.restart_needed {
        lines.push(RESTART_NEEDED.to_owned());
    }
    if let Some(r) = &info.update {
        lines.push(format!(
            "Update:      Gigapair {} is available (`gigapair check-update`)",
            r.version
        ));
    }
    lines.join("\n")
}

pub fn service_status(installed: bool, location: Option<&str>, running: bool) -> String {
    format!(
        "Starts at login: {}{}\nRunning:         {}",
        if installed { "yes" } else { "no" },
        location
            .filter(|_| installed)
            .map(|l| format!(" ({l})"))
            .unwrap_or_default(),
        if running { "yes" } else { "no" }
    )
}

pub fn reset_intro(downloads: &str) -> String {
    format!(
        "This deletes everything Gigapair keeps on this device: your contacts, this device's identity, the transfer history and queue, the settings and the logs. Transfers in progress are cancelled and Gigapair stops starting at login. Your contacts aren't told anything: to them this device just appears offline.
Received files are kept (by default in {downloads}).
To use Gigapair again afterwards, every contact must pair again."
    )
}

pub const RESET_QUESTION: &str = "Type delete to confirm: ";
pub const RESET_NEED_TTY_OR_YES: &str =
    "can't ask for confirmation without a terminal; pass --yes to delete this device's data";
pub const RESET_CANCELLED: &str = "Nothing was deleted.";
pub const RESET_DONE: &str =
    "Gigapair's data was deleted from this device. You can uninstall Gigapair now.";
pub const RESET_PARTIAL: &str = "Gigapair's data was deleted, except for these (probably in use by another program, such as the desktop app; delete them by hand):";

pub const NO_LOGS: &str = "No log files yet.";
pub const LOGS_HINT: &str = "Newest first. Attach these files when reporting a problem; they contain no keys or pairing codes.";

pub const CHECKING_UPDATES: &str = "Asking GitHub for the latest release...";

pub fn update_available(current: &str, newer: &str, prerelease: bool, url: &str) -> String {
    let kind = if prerelease { " (pre-release)" } else { "" };
    format!(
        "Gigapair {newer}{kind} is available; you have {current}.\nRelease notes and downloads: {url}\nDownload it and install it over this version: your contacts, settings and history are kept."
    )
}

pub fn not_installable(version: &str, url: &str) -> String {
    format!(
        "Gigapair {version} can't be installed from here: only a Windows copy installed with the MSI updates itself. Download it: {url}"
    )
}

pub fn downloading_update(version: &str) -> String {
    format!("Downloading Gigapair {version}...")
}

pub fn installing_update(version: &str) -> String {
    format!(
        "Installing Gigapair {version}: accept Windows' request for administrator rights. The app and the service close, and the service starts again when it's done."
    )
}

pub fn up_to_date(current: &str) -> String {
    format!("Gigapair {current} is the latest version.")
}
