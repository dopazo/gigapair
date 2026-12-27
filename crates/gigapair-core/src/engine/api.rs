//! Requests from clients, mapped onto the engine.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{EngineError, EngineResult, Inner, recv, send};
use crate::api::{ConfigEntry, Event, Request, Response, StatusInfo};
use crate::config::KEYS;
use crate::types::{
    Contact, DETAILS_MAX_FILES, Direction, FileEntry, TransferDetails, TransferInfo,
    TransferStatus, short_id,
};
use crate::wire::{Notice, PROTOCOL_VERSION, PeerRequest};

/// Settings read once, when the service starts. Clients learn that one
/// changed from `StatusInfo::restart_needed`.
const RESTART_KEYS: [&str; 5] = [
    "relay_url",
    "discovery",
    "key_storage",
    "congestion_local",
    "congestion_internet",
];

impl super::Engine {
    /// Handles one client request. `Hello`, `Subscribe`, `Shutdown` and
    /// `Reset` are connection-level and handled by the service.
    pub async fn handle(&self, req: Request) -> Response {
        match self.inner.handle(req).await {
            Ok(r) => r,
            Err(e) => Response::Error {
                message: e.to_string(),
            },
        }
    }

    /// Sends files to a contact (convenience for tests and embedders).
    pub async fn send_files(
        &self,
        contact: &str,
        paths: Vec<PathBuf>,
    ) -> EngineResult<(TransferInfo, Vec<String>)> {
        let c = self.inner.resolve_contact(contact)?;
        send::create(&self.inner, &c, paths).await
    }

    pub fn transfer(&self, id: &str) -> Option<TransferInfo> {
        self.inner.transfer_info(id)
    }

    pub fn contacts(&self) -> EngineResult<Vec<Contact>> {
        self.inner.contacts()
    }

    /// Before this device's data is deleted: stops every transfer and
    /// removes partial downloads, then tells clients ([`Event::Reset`]) not
    /// to start the service again. Contacts are not told anything: to them
    /// this device just stops answering, like one that is switched off, so
    /// they don't learn that Gigapair was reset or uninstalled here.
    pub async fn prepare_reset(&self) {
        let inner = &self.inner;
        for row in inner.db.active_transfers().unwrap_or_default() {
            inner.stop_task(&row.id);
            let _ = inner
                .db
                .set_error(&row.id, Some("This device's data was deleted"));
            inner.set_note(&row.id, None);
            inner.set_status(&row.id, TransferStatus::Cancelled);
            if row.direction == Direction::Receive {
                recv::cleanup_partial(&row);
            }
        }
        inner.emit(Event::Reset);
    }
}

impl Inner {
    async fn handle(self: &Arc<Self>, req: Request) -> EngineResult<Response> {
        Ok(match req {
            Request::Hello { .. } | Request::Subscribe | Request::Shutdown | Request::Reset => {
                return Err(EngineError::user("not supported here"));
            }
            Request::Status => Response::Status(self.status()),

            Request::PairCreate => {
                let (code, expires_at) = self.pair_create();
                Response::PairCode { code, expires_at }
            }
            Request::PairJoin { code } => Response::PendingPair(self.pair_join(&code).await?),
            Request::PairConfirm { id, name } => Response::Contact(self.pair_confirm(&id, &name)?),
            Request::PairReject { id } => {
                self.pair_reject(&id)?;
                Response::Ok
            }
            Request::PendingPairs => Response::PendingPairs(self.pending_pairs()),

            Request::Contacts => Response::Contacts(self.contacts()?),
            Request::ContactRename { contact, name } => {
                let c = self.resolve_contact(&contact)?;
                let name = name.trim();
                if name.is_empty() {
                    return Err(EngineError::user("the name can't be empty"));
                }
                if self.unique_contact_name(name, &c.node_id)? != name {
                    return Err(EngineError::user(format!(
                        "another contact is already called {name:?}; choose another name"
                    )));
                }
                self.db.rename_contact(&c.node_id, name)?;
                self.emit(Event::ContactsChanged);
                Response::Ok
            }
            Request::ContactRemove { contact } => {
                let c = self.resolve_contact(&contact)?;
                self.db.remove_contact(&c.node_id)?;
                self.cancel_peer_transfers(&c.node_id, true);
                self.notify_peer(c.node_id.clone(), PeerRequest::Unpair);
                self.online
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&c.node_id);
                self.emit(Event::ContactsChanged);
                Response::Ok
            }
            Request::ContactTrust {
                contact,
                auto_accept,
            } => {
                let c = self.resolve_contact(&contact)?;
                self.db.set_auto_accept(&c.node_id, auto_accept)?;
                self.emit(Event::ContactsChanged);
                Response::Ok
            }

            Request::Send { contact, paths } => {
                if paths.is_empty() {
                    return Err(EngineError::user("choose at least one file or folder"));
                }
                let c = self.resolve_contact(&contact)?;
                let (transfer, warnings) =
                    send::create(self, &c, paths.into_iter().map(PathBuf::from).collect()).await?;
                Response::Sent { transfer, warnings }
            }
            Request::Requests => Response::Transfers(
                self.db
                    .active_transfers()?
                    .iter()
                    .filter(|r| {
                        r.direction == Direction::Receive
                            && r.status == TransferStatus::PendingAccept
                    })
                    .map(|r| self.info(r))
                    .collect(),
            ),
            Request::Accept { id, dest_dir } => {
                let id = self.resolve_transfer(&id)?;
                recv::accept(self, &id, dest_dir.map(PathBuf::from))?;
                Response::Transfer(self.info_or_err(&id)?)
            }
            Request::Reject { id } => {
                let id = self.resolve_transfer(&id)?;
                recv::reject(self, &id)?;
                Response::Transfer(self.info_or_err(&id)?)
            }
            Request::Transfers => Response::Transfers(
                self.db
                    .active_transfers()?
                    .iter()
                    .map(|r| self.info(r))
                    .collect(),
            ),
            Request::History { limit } => Response::Transfers(
                self.db
                    .history(limit.clamp(1, 10_000))?
                    .iter()
                    .map(|r| self.info(r))
                    .collect(),
            ),
            Request::ClearHistory => {
                // A failed download keeps its partial data for a retry;
                // without the row nothing could resume or delete it.
                for row in self.db.history(u32::MAX)? {
                    if row.direction == Direction::Receive {
                        recv::cleanup_partial(&row);
                    }
                }
                self.db.clear_history()?;
                Response::Ok
            }
            Request::HistoryRemove { id } => {
                let id = self.resolve_transfer(&id)?;
                let row = self.row(&id)?;
                if !row.status.is_terminal() {
                    return Err(EngineError::user(
                        "this transfer hasn't finished; cancel it first, then remove it",
                    ));
                }
                if row.direction == Direction::Receive {
                    recv::cleanup_partial(&row);
                }
                self.db.delete_transfer(&id)?;
                Response::Ok
            }
            Request::TransferDetails { id } => {
                let id = self.resolve_transfer(&id)?;
                Response::Details(self.details(&id)?)
            }
            Request::Pause { id } => {
                let id = self.resolve_transfer(&id)?;
                self.pause(&id)?;
                Response::Transfer(self.info_or_err(&id)?)
            }
            Request::Resume { id } => {
                let id = self.resolve_transfer(&id)?;
                self.resume(&id)?;
                Response::Transfer(self.info_or_err(&id)?)
            }
            Request::Cancel { id } => {
                let id = self.resolve_transfer(&id)?;
                self.cancel(&id)?;
                Response::Transfer(self.info_or_err(&id)?)
            }
            Request::Retry { id } => {
                let id = self.resolve_transfer(&id)?;
                self.retry(&id).await?
            }

            Request::Relay { id, allow } => {
                let id = self.resolve_transfer(&id)?;
                let row = self.row(&id)?;
                if row.status.is_terminal() || row.direction != Direction::Send {
                    return Err(EngineError::user(
                        "only the sending device decides about the relay, while the transfer is unfinished",
                    ));
                }
                send::answer_relay(self, &row, allow)?;
                Response::Transfer(self.info_or_err(&id)?)
            }

            Request::ConfigGet { key } => {
                let cfg = self.config().clone();
                let keys: Vec<&str> = match &key {
                    Some(k) => vec![k.as_str()],
                    None => KEYS.to_vec(),
                };
                let mut out = Vec::new();
                for k in keys {
                    let value = cfg.get(k).map_err(|e| EngineError::user(e.to_string()))?;
                    out.push(ConfigEntry {
                        key: k.to_owned(),
                        value,
                    });
                }
                Response::Config(out)
            }
            Request::ConfigSet { key, value } => {
                self.config_set(&key, &value)?;
                Response::Ok
            }
            Request::AckRelayNotice => {
                self.config().relay_notice_shown = true;
                self.save_config()?;
                Response::Ok
            }
            Request::DownloadUpdate => Response::UpdateReady(
                crate::update::download(&self.dirs)
                    .await
                    .map_err(|e| EngineError::user(e.to_string()))?,
            ),
            Request::CheckUpdate => Response::Update(
                crate::update::check()
                    .await
                    .map_err(|e| EngineError::user(e.to_string()))?,
            ),
        })
    }

    fn status(&self) -> StatusInfo {
        let cfg = self.config().clone();
        let active = self.db.active_transfers().unwrap_or_default();
        StatusInfo {
            node_id: self.endpoint.id().to_string(),
            device_name: cfg.effective_device_name(),
            service_version: env!("CARGO_PKG_VERSION").to_owned(),
            protocol_version: PROTOCOL_VERSION,
            home_relay: self
                .endpoint
                .addr()
                .relay_urls()
                .next()
                .map(|u| u.to_string()),
            direct_only: cfg.direct_only,
            keep_awake_enabled: cfg.keep_awake,
            keeping_awake: self.keeping_awake.load(Ordering::Relaxed),
            relay_notice_shown: cfg.relay_notice_shown,
            download_dir: cfg
                .effective_download_dir(&self.dirs.downloads)
                .display()
                .to_string(),
            active_transfers: active.iter().filter(|r| r.status.is_active()).count() as u32,
            pending_requests: active
                .iter()
                .filter(|r| {
                    r.direction == Direction::Receive && r.status == TransferStatus::PendingAccept
                })
                .count() as u32,
            restart_needed: self.restart_needed(&cfg),
            update: self
                .update
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
        }
    }

    fn info_or_err(&self, id: &str) -> EngineResult<TransferInfo> {
        self.transfer_info(id)
            .ok_or_else(|| EngineError::user("no such transfer"))
    }

    /// Finds a contact by node id, name or unique prefix of either. A name
    /// shared by several contacts is ambiguous, never resolved to one of
    /// them at random.
    pub(super) fn resolve_contact(&self, query: &str) -> EngineResult<Contact> {
        let q = query.trim();
        let contacts = self.contacts()?;
        if let Some(c) = contacts.iter().find(|c| c.node_id == q) {
            return Ok(c.clone());
        }
        let exact: Vec<&Contact> = contacts
            .iter()
            .filter(|c| c.name.to_lowercase() == q.to_lowercase())
            .collect();
        let ql = q.to_lowercase();
        let matches: Vec<&Contact> = if exact.is_empty() {
            contacts
                .iter()
                .filter(|c| {
                    (q.len() >= 4 && c.node_id.starts_with(q))
                        || c.name.to_lowercase().starts_with(&ql)
                })
                .collect()
        } else {
            exact
        };
        match matches.as_slice() {
            [one] => Ok((*one).clone()),
            [] => Err(EngineError::user(format!(
                "no contact matches {q:?}; run `gigapair contacts` to list them"
            ))),
            many => Err(EngineError::user(format!(
                "{q:?} matches several contacts ({}); use more of the name, or the start of the node id",
                many.iter()
                    .map(|c| format!("{} {}", c.name, short_id(&c.node_id)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    }

    /// `name`, or `name (2)`, `name (3)`… if another contact already uses
    /// it (any case), so every contact can be named on its own.
    pub(super) fn unique_contact_name(&self, name: &str, node: &str) -> EngineResult<String> {
        let taken: Vec<String> = self
            .contacts()?
            .into_iter()
            .filter(|c| c.node_id != node)
            .map(|c| c.name.to_lowercase())
            .collect();
        let mut candidate = name.to_owned();
        let mut n = 2;
        while taken.contains(&candidate.to_lowercase()) {
            candidate = format!("{name} ({n})");
            n += 1;
        }
        Ok(candidate)
    }

    /// Finds a transfer by id or unique prefix.
    fn resolve_transfer(&self, query: &str) -> EngineResult<String> {
        let q = query.trim();
        if q.is_empty() || !q.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(EngineError::user(format!("{q:?} is not a transfer id")));
        }
        let ids = self.db.resolve_transfer_id(&q.to_ascii_lowercase())?;
        match ids.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(EngineError::user(format!("no transfer with id {q}"))),
            _ => Err(EngineError::user(format!(
                "{q} matches several transfers; use more characters"
            ))),
        }
    }

    fn details(&self, id: &str) -> EngineResult<TransferDetails> {
        let row = self.row(id)?;
        let files = self.db.files(id)?;
        let locations = match row.direction {
            Direction::Send => row.sources.clone(),
            Direction::Receive => {
                // A top-level folder once (however many files it holds),
                // each top-level file on its own.
                let mut folders: Vec<&str> = Vec::new();
                let mut out: Vec<String> = Vec::new();
                let dest = row.dest_dir.as_deref().map(std::path::Path::new);
                for f in files.iter().filter(|f| f.done) {
                    match (recv::split_root(&f.rel_path), dest) {
                        ((root, Some(_)), Some(dest)) => {
                            if folders.contains(&root) {
                                continue;
                            }
                            folders.push(root);
                            if let Some(name) = self.db.root_name(id, root)? {
                                out.push(dest.join(name).display().to_string());
                            }
                        }
                        _ => out.extend(f.final_path.clone()),
                    }
                }
                out
            }
        };
        let all_sent = row.direction == Direction::Send && row.status == TransferStatus::Completed;
        Ok(TransferDetails {
            transfer: self.info(&row),
            more_files: files.len().saturating_sub(DETAILS_MAX_FILES) as u64,
            files: files
                .into_iter()
                .take(DETAILS_MAX_FILES)
                .map(|f| FileEntry {
                    path: f.rel_path,
                    size: f.size,
                    done: f.done || all_sent,
                })
                .collect(),
            locations,
        })
    }

    fn row(&self, id: &str) -> EngineResult<crate::db::TransferRow> {
        self.db
            .transfer(id)?
            .ok_or_else(|| EngineError::user("no such transfer"))
    }

    fn pause(self: &Arc<Self>, id: &str) -> EngineResult<()> {
        let row = self.row(id)?;
        if row.status.is_terminal() {
            return Err(EngineError::user("this transfer has already finished"));
        }
        if row.status == TransferStatus::PendingAccept {
            return Err(EngineError::user("accept or reject this request first"));
        }
        if row.status == TransferStatus::Paused {
            return Ok(());
        }
        self.stop_task(id);
        self.flush_progress(id);
        self.set_note(id, None);
        self.set_status(id, TransferStatus::Paused);
        self.notify_peer(
            row.peer,
            PeerRequest::Notice {
                transfer_id: id.to_owned(),
                notice: Notice::Paused,
            },
        );
        Ok(())
    }

    fn resume(self: &Arc<Self>, id: &str) -> EngineResult<()> {
        let row = self.row(id)?;
        if row.status != TransferStatus::Paused {
            return Ok(());
        }
        match row.direction {
            Direction::Send => {
                let needs_hash = self.db.files(id)?.iter().any(|f| f.root_hash.is_none());
                if needs_hash {
                    if !self.unpause(id, TransferStatus::Preparing) {
                        return Ok(());
                    }
                    send::start_prepare(self, id);
                } else {
                    if !self.unpause(id, TransferStatus::WaitingAccept) {
                        return Ok(());
                    }
                    send::start_offer(self, id);
                }
            }
            Direction::Receive => {
                if !self.unpause(id, TransferStatus::Queued) {
                    return Ok(());
                }
                recv::start_download(self, id);
            }
        }
        self.notify_peer(
            row.peer,
            PeerRequest::Notice {
                transfer_id: id.to_owned(),
                notice: Notice::Resumed,
            },
        );
        Ok(())
    }

    fn cancel(self: &Arc<Self>, id: &str) -> EngineResult<()> {
        let row = self.row(id)?;
        if row.status.is_terminal() {
            return Err(EngineError::user("this transfer has already finished"));
        }
        if row.direction == Direction::Receive && row.status == TransferStatus::PendingAccept {
            return recv::reject(self, id);
        }
        self.stop_task(id);
        self.flush_progress(id);
        self.set_note(id, None);
        self.set_status(id, TransferStatus::Cancelled);
        if row.direction == Direction::Receive {
            recv::cleanup_partial(&row);
        }
        self.notify_peer(
            row.peer,
            PeerRequest::Notice {
                transfer_id: id.to_owned(),
                notice: Notice::Cancelled,
            },
        );
        Ok(())
    }

    async fn retry(self: &Arc<Self>, id: &str) -> EngineResult<Response> {
        let row = self.row(id)?;
        match (row.direction, row.status) {
            (Direction::Send, s) if s.is_terminal() => {
                if row.sources.is_empty() {
                    return Err(EngineError::user("the original files are not known"));
                }
                let c = self.resolve_contact(&row.peer)?;
                let (transfer, warnings) =
                    send::create(self, &c, row.sources.iter().map(PathBuf::from).collect()).await?;
                Ok(Response::Sent { transfer, warnings })
            }
            (Direction::Receive, TransferStatus::Failed) => {
                let _ = self.db.set_error(id, None);
                self.db.reopen(id, TransferStatus::Queued)?;
                self.emit_transfer(id);
                recv::start_download(self, id);
                Ok(Response::Transfer(self.info_or_err(id)?))
            }
            (Direction::Receive, s) if s.is_terminal() => {
                Err(EngineError::user("ask the sender to send it again"))
            }
            _ => Err(EngineError::user(
                "only finished transfers can be retried; use resume for paused ones",
            )),
        }
    }

    /// Cancels every unfinished transfer with `node` (contact removed).
    pub(super) fn cancel_peer_transfers(self: &Arc<Self>, node: &str, notify: bool) {
        let rows = self.db.active_transfers().unwrap_or_default();
        for row in rows.into_iter().filter(|r| r.peer == node) {
            self.stop_task(&row.id);
            let _ = self.db.set_error(&row.id, Some("Contact removed"));
            self.set_note(&row.id, None);
            self.set_status(&row.id, TransferStatus::Cancelled);
            if row.direction == Direction::Receive {
                recv::cleanup_partial(&row);
            }
            if notify {
                self.notify_peer(
                    row.peer.clone(),
                    PeerRequest::Notice {
                        transfer_id: row.id.clone(),
                        notice: Notice::Cancelled,
                    },
                );
            }
        }
    }

    /// Fewer parallel downloads than the running service allows: slots are
    /// only taken away by a restart.
    fn slots_lowered(&self) -> bool {
        (self.config().max_parallel_downloads as u64) < self.slot_count.load(Ordering::Relaxed)
    }

    /// Whether a setting differs from what the running service started
    /// with and only a restart applies it.
    fn restart_needed(&self, now: &crate::config::Config) -> bool {
        self.slots_lowered()
            || RESTART_KEYS
                .iter()
                .any(|k| now.get(k).ok() != self.started_with.get(k).ok())
    }

    fn config_set(self: &Arc<Self>, key: &str, value: &str) -> EngineResult<()> {
        if key == "download_dir" && !value.trim().is_empty() {
            let p = PathBuf::from(value.trim());
            if !p.is_absolute() {
                return Err(EngineError::user("download_dir must be an absolute path"));
            }
            std::fs::create_dir_all(&p)
                .map_err(|e| EngineError::user(format!("could not create {}: {e}", p.display())))?;
        }
        {
            let mut cfg = self.config();
            cfg.set(key, value)
                .map_err(|e| EngineError::user(e.to_string()))?;
            if key == "max_parallel_downloads" {
                let new = cfg.max_parallel_downloads as u64;
                let old = self.slot_count.load(Ordering::Relaxed);
                if new > old {
                    self.download_slots.add_permits((new - old) as usize);
                    self.slot_count.store(new, Ordering::Relaxed);
                }
            }
        }
        self.save_config()?;
        // Transfers waiting for an answer don't need one any more.
        if key == "ask_before_relay" && !self.config().ask_before_relay {
            for row in self.db.active_transfers()? {
                let asked = self
                    .live()
                    .get(&row.id)
                    .is_some_and(|l| l.relay_question.is_some());
                if asked {
                    send::answer_relay(self, &row, false)?;
                }
            }
        }
        Ok(())
    }
}
