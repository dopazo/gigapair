//! The local API between clients (app, CLI) and the `gigapaird` service.
//!
//! Every client capability lives here first, so the app and the CLI stay at
//! feature parity (RF-10).

use serde::{Deserialize, Serialize};

use crate::types::{Contact, PendingPair, TransferDetails, TransferInfo};
use crate::update::{Release, UpdateInfo, UpdateReady};

/// Bumped on incompatible changes to [`Request`], [`Response`] or [`Event`].
pub const IPC_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// First message on every connection.
    Hello {
        version: u32,
        client: String,
    },
    Status,

    /// Create a one-time pairing code.
    PairCreate,
    /// Use the other device's code.
    PairJoin {
        code: String,
    },
    /// Confirm that the fingerprint matches and name the contact.
    PairConfirm {
        id: String,
        name: String,
    },
    PairReject {
        id: String,
    },
    PendingPairs,

    Contacts,
    /// `contact` is a name or a node id (or a unique prefix of one).
    ContactRename {
        contact: String,
        name: String,
    },
    ContactRemove {
        contact: String,
    },
    ContactTrust {
        contact: String,
        auto_accept: bool,
    },

    Send {
        contact: String,
        /// Absolute paths of files and folders.
        paths: Vec<String>,
    },
    /// Incoming offers waiting for an answer.
    Requests,
    /// `id` may be a unique prefix.
    Accept {
        id: String,
        dest_dir: Option<String>,
    },
    Reject {
        id: String,
    },
    /// Transfers that are not finished.
    Transfers,
    History {
        limit: u32,
    },
    ClearHistory,
    /// Removes one finished transfer from the history. `id` may be a
    /// unique prefix. Files are not touched.
    HistoryRemove {
        id: String,
    },
    /// One transfer with its files and locations. Answered with
    /// [`Response::Details`].
    TransferDetails {
        id: String,
    },
    Pause {
        id: String,
    },
    Resume {
        id: String,
    },
    Cancel {
        id: String,
    },
    /// Send the same files again (failed or cancelled outgoing transfer).
    Retry {
        id: String,
    },

    /// Answers `TransferInfo::relay_question`: send through the relay, or
    /// look for a direct connection again.
    Relay {
        id: String,
        allow: bool,
    },

    /// `None` lists every setting.
    ConfigGet {
        key: Option<String>,
    },
    ConfigSet {
        key: String,
        value: String,
    },
    /// Records that the relay explanation was shown.
    AckRelayNotice,
    /// Asks GitHub whether a newer release exists (see [`crate::update`]). Answered with [`Response::Update`].
    CheckUpdate,
    /// Downloads the newer release's installer, where this copy can install
    /// it ([`crate::update::Release::installable`]). Answered with
    /// [`Response::UpdateReady`]; the client runs it, as the service has no
    /// window for the administrator prompt.
    DownloadUpdate,

    /// Turns this connection into a stream of [`Event`]s.
    Subscribe,
    /// Stops the service.
    Shutdown,
    /// Before deleting this device's data: stops every transfer, tells
    /// clients ([`Event::Reset`]) and stops the service. Contacts are not
    /// told: to them this device just goes offline. The client then deletes the data
    /// ([`crate::reset::wipe`]) once the service has exited.
    Reset,
}

// Adjacently tagged: internally tagged enums can't hold lists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Response {
    Ok,
    Hello {
        version: u32,
        service_version: String,
    },
    Status(StatusInfo),
    PairCode {
        code: String,
        expires_at: i64,
    },
    PendingPair(PendingPair),
    PendingPairs(Vec<PendingPair>),
    Contact(Contact),
    Contacts(Vec<Contact>),
    Sent {
        transfer: TransferInfo,
        warnings: Vec<String>,
    },
    Transfer(TransferInfo),
    Transfers(Vec<TransferInfo>),
    Config(Vec<ConfigEntry>),
    Update(UpdateInfo),
    UpdateReady(UpdateReady),
    Details(TransferDetails),
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigEntry {
    pub key: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusInfo {
    pub node_id: String,
    pub device_name: String,
    pub service_version: String,
    pub protocol_version: u32,
    /// Home relay this device is reachable through.
    pub home_relay: Option<String>,
    pub direct_only: bool,
    pub keep_awake_enabled: bool,
    /// The computer is currently being kept awake.
    pub keeping_awake: bool,
    pub relay_notice_shown: bool,
    pub download_dir: String,
    pub active_transfers: u32,
    pub pending_requests: u32,
    /// A setting changed that only applies once the service restarts.
    #[serde(default)]
    pub restart_needed: bool,
    /// A newer release, found by the daily check (`auto_check_updates`).
    #[serde(default)]
    pub update: Option<Release>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    /// A transfer was created or changed.
    Transfer(TransferInfo),
    /// A new offer needs the user's answer.
    IncomingRequest(TransferInfo),
    /// Another device used our pairing code; confirm the fingerprint.
    PairRequest(PendingPair),
    PairCompleted(Contact),
    ContactsChanged,
    /// The first transfer through a relay: explain what the relay sees.
    RelayFirstUse {
        relay: String,
    },
    KeepAwake {
        active: bool,
    },
    Notice {
        message: String,
    },
    /// The daily check (`auto_check_updates`) found a newer release.
    UpdateAvailable(Release),
    /// This device's data is being deleted and the service is stopping:
    /// clients must not start it again.
    Reset,
}

/// Explanation shown the first time a relay is used (spec, "Arquitectura").
pub const RELAY_NOTICE: &str = "A relay can't open your files, which are end-to-end encrypted. \
It does see both IP addresses, when you send and how much. To avoid relays, turn on \
\"direct only\" in the settings.";

/// The service's answer to a request it can't read: one added after its
/// version, from a newer app or CLI. Normally an older service is restarted
/// before that can happen ([`crate::ipc::connect_or_spawn`]), but not when
/// both report the same version (a development build next to an installed
/// one).
pub fn unknown_request(service_version: &str) -> String {
    format!(
        "the running Gigapair service ({service_version}) doesn't support this; it is older than the program that asked. Restart it so the newer version runs: `gigapair service stop`, then open Gigapair again (or `gigapair service start`)"
    )
}

/// What using a relay means and what to check first, for the question of
/// whether to use it anyway.
pub fn relay_advice(name: &str, same_network: bool) -> String {
    let check = if same_network {
        same_network_hint(name)
    } else {
        "Before continuing, check on both devices: VPN off, Gigapair allowed in the firewall, \
same Wi-Fi if you're together."
            .to_owned()
    };
    format!(
        "The files would go through a relay, a server in between. It works, but it's usually much slower than a direct connection. {check}"
    )
}

/// Next to an unfinished transfer that goes through a relay.
pub fn relay_in_use(name: &str, same_network: bool) -> String {
    let text = format!(
        "Gigapair couldn't connect directly to {name}, so this goes through a relay, a server in between. It works, but it's usually slower."
    );
    if same_network {
        format!("{text} {}", same_network_hint(name))
    } else {
        text
    }
}

/// What to do when the other device looks to be on the same local network.
fn same_network_hint(name: &str) -> String {
    format!("You and {name} seem to share a router. Put both on the same Wi-Fi, or on cable.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Direction, TransferStatus};

    fn sample_transfer() -> TransferInfo {
        TransferInfo {
            id: "ab".into(),
            direction: Direction::Send,
            peer_id: "p".into(),
            peer_name: "Ana".into(),
            status: TransferStatus::Transferring,
            label: "x".into(),
            total_bytes: 1,
            done_bytes: 0,
            file_count: 1,
            speed_bps: 0,
            eta_secs: None,
            stats: Some(crate::types::TransferStats {
                avg_bps: 1,
                peak_bps: 2,
                active_ms: 3,
            }),
            speed_samples: vec![1, 2],
            conn: None,
            relay_question: None,
            error: None,
            note: None,
            dest_dir: None,
            created_at: 0,
            finished_at: None,
        }
    }

    fn roundtrip<T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(v: T) {
        let text = serde_json::to_string(&v).unwrap();
        assert!(!text.contains('\n'));
        let back: T = serde_json::from_str(&text).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn every_message_serializes() {
        let contact = Contact {
            node_id: "n".into(),
            name: "Ana".into(),
            auto_accept: false,
            online: true,
            last_seen: None,
            added_at: 0,
        };
        let pending = PendingPair {
            id: "1".into(),
            node_id: "n".into(),
            remote_name: "r".into(),
            fingerprint: "a b c d".into(),
            incoming: true,
            expires_at: 0,
        };
        for r in [
            Response::Ok,
            Response::Hello {
                version: 1,
                service_version: "x".into(),
            },
            Response::PairCode {
                code: "c".into(),
                expires_at: 1,
            },
            Response::PendingPair(pending.clone()),
            Response::PendingPairs(vec![pending.clone()]),
            Response::Contact(contact.clone()),
            Response::Contacts(vec![contact.clone()]),
            Response::Sent {
                transfer: sample_transfer(),
                warnings: vec!["w".into()],
            },
            Response::Transfer(sample_transfer()),
            Response::Transfers(vec![sample_transfer()]),
            Response::Config(vec![ConfigEntry {
                key: "k".into(),
                value: None,
            }]),
            Response::Update(UpdateInfo {
                current: "0.1.0".into(),
                newer: Some(crate::update::Release {
                    version: "0.2.0".into(),
                    url: "u".into(),
                    prerelease: false,
                    installable: false,
                }),
                releases_url: "r".into(),
            }),
            Response::Details(TransferDetails {
                transfer: sample_transfer(),
                files: vec![crate::types::FileEntry {
                    path: "a/b.txt".into(),
                    size: 3,
                    done: true,
                }],
                more_files: 0,
                locations: vec!["/x/a".into()],
            }),
            Response::Error {
                message: "e".into(),
            },
        ] {
            roundtrip(r);
        }
        for e in [
            Event::Transfer(sample_transfer()),
            Event::IncomingRequest(sample_transfer()),
            Event::PairRequest(pending),
            Event::PairCompleted(contact),
            Event::ContactsChanged,
            Event::RelayFirstUse { relay: "r".into() },
            Event::KeepAwake { active: true },
            Event::Notice {
                message: "m".into(),
            },
        ] {
            roundtrip(e);
        }
        for r in [
            Request::Status,
            Request::Send {
                contact: "a".into(),
                paths: vec!["/x".into()],
            },
            Request::ConfigGet { key: None },
            Request::History { limit: 3 },
            Request::CheckUpdate,
            Request::DownloadUpdate,
            Request::Relay {
                id: "ab".into(),
                allow: true,
            },
            Request::HistoryRemove { id: "ab".into() },
            Request::TransferDetails { id: "ab".into() },
        ] {
            roundtrip(r);
        }
    }
}
