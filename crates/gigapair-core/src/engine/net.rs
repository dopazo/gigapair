//! Endpoint setup, connections and the incoming request dispatcher.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::endpoint::{
    ConnectOptions, Connection, ConnectionStats, FrameStats, PathEvent, QuicTransportConfig,
    RecvStream, SendStream, VarInt, presets,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, SecretKey, TransportAddr};
use n0_future::StreamExt;

use super::pace::{Pace, PaceFactory, is_local_path};
use super::{EngineError, EngineResult, Inner, NetworkMode, pair, recv, send};
use crate::config::Config;
use crate::types::{ConnInfo, ConnKind};
use crate::wire::{
    ALPN, ErrorCode, MAX_MESSAGE, MAX_STRANGER_MESSAGE, PROTOCOL_VERSION, PeerRequest,
    PeerResponse, WireError, read_msg, read_msg_max, write_msg,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const PING_INTERVAL: Duration = Duration::from_secs(45);
const PING_TIMEOUT: Duration = Duration::from_secs(15);
/// For a contact whose connection just closed. If it is there after all but
/// slow to answer, the next round of pings corrects it.
const RECHECK_TIMEOUT: Duration = Duration::from_secs(8);
/// How long to wait for the answer to a request.
pub(super) const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("could not reach the other device: {0}")]
    Connect(String),
    #[error("{0}")]
    Wire(#[from] WireError),
    #[error("{message}")]
    Remote { code: ErrorCode, message: String },
    #[error("unexpected answer from the other device")]
    Unexpected,
}

impl From<std::io::Error> for NetError {
    fn from(e: std::io::Error) -> Self {
        Self::Wire(WireError::Io(e))
    }
}

/// Binds the endpoint, reusing the UDP port of the last run when possible
/// so the direct addresses contacts remember stay valid across restarts
/// (useful on a LAN, or when relays are unreachable).
pub(super) async fn bind_endpoint(
    config: &Config,
    key: SecretKey,
    mode: NetworkMode,
    port_file: &std::path::Path,
) -> EngineResult<Endpoint> {
    let saved: Option<u16> = std::fs::read_to_string(port_file)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .filter(|p| *p != 0);
    let endpoint = match saved {
        Some(port) => match bind_on(config, key.clone(), mode, port).await {
            Ok(ep) => ep,
            Err(e) => {
                tracing::info!("UDP port {port} is not available ({e}); using a new one");
                bind_on(config, key, mode, 0).await?
            }
        },
        None => bind_on(config, key, mode, 0).await?,
    };
    if let Some(port) = endpoint
        .bound_sockets()
        .iter()
        .find(|a| a.is_ipv4())
        .map(|a| a.port())
        && Some(port) != saved
    {
        let _ = std::fs::write(port_file, port.to_string());
    }
    Ok(endpoint)
}

/// Per-stream flow-control window: how much data the sender may have
/// unacknowledged or unread on one stream. Throughput is capped at
/// `window / RTT` (2 MiB: about 50 MB/s at 40 ms, 200 MB/s at 10 ms).
///
/// It can't simply be made larger. noq (iroh's QUIC) keeps each received
/// full packet as its own buffer chunk until the application reads it, and
/// closes the connection with "too many gaps in stream buffer" once a stream
/// holds more than `NOQ_COMPACT_THRESHOLD` chunks, even when no data is
/// missing. That happens whenever the receiver's disk and hashing fall
/// behind the network. A 64 MiB window let that happen about once a second
/// on a fast link; the window must stay below that many packets.
const STREAM_WINDOW: u32 = 2 * 1024 * 1024;

/// `COMPACT_THRESHOLD` in noq-proto 1.4.0 (`connection/assembler.rs`).
const NOQ_COMPACT_THRESHOLD: u32 = 2048;
/// Smallest stream payload per packet: QUIC's minimum MTU (1200) less
/// packet and frame headers.
const MIN_STREAM_PAYLOAD: u32 = 1100;
const _: () = assert!(STREAM_WINDOW / MIN_STREAM_PAYLOAD < NOQ_COMPACT_THRESHOLD);

/// Connection-wide receive window.
const CONN_WINDOW: u32 = 4 * STREAM_WINDOW;
/// The same on a local network. Less data in flight stays in the CPU cache,
/// which made transfers over 10% faster on loopback; over longer round
/// trips it would cap the speed instead (1 MiB at 40 ms: 25 MB/s).
const LAN_CONN_WINDOW: u32 = 1024 * 1024;
/// Round trip that counts as a local network when a stream starts.
const LAN_RTT: Duration = Duration::from_millis(3);
/// Round trip past which the small window would hold the stream back. Above
/// `LAN_RTT` because the transfer's own queueing adds to it.
const LAN_RTT_MAX: Duration = Duration::from_millis(5);

/// Picks the receive window of a connection for one file stream.
pub(super) struct ReceiveWindow {
    small: bool,
}

impl ReceiveWindow {
    pub(super) fn start(conn: &Connection) -> Self {
        let small = selected_rtt(conn).is_some_and(|rtt| rtt <= LAN_RTT);
        let window = if small { LAN_CONN_WINDOW } else { CONN_WINDOW };
        conn.set_receive_window(VarInt::from_u32(window));
        Self { small }
    }

    /// Goes back to the full window, for the rest of the stream, if the
    /// round trip grew (e.g. the path moved to a relay).
    pub(super) fn adjust(&mut self, conn: &Connection) {
        if self.small && selected_rtt(conn).is_none_or(|rtt| rtt > LAN_RTT_MAX) {
            self.small = false;
            conn.set_receive_window(VarInt::from_u32(CONN_WINDOW));
        }
    }
}

fn selected_rtt(conn: &Connection) -> Option<Duration> {
    let paths = conn.paths();
    let path = paths.iter().find(|p| p.is_selected())?;
    Some(path.stats().rtt)
}

fn transport_config(pace: Arc<Pace>) -> QuicTransportConfig {
    // The congestion controller only paces what this side sends, so each
    // device's setting governs its own uploads.
    QuicTransportConfig::builder()
        .stream_receive_window(VarInt::from_u32(STREAM_WINDOW))
        .receive_window(VarInt::from_u32(CONN_WINDOW))
        .send_window(2 * u64::from(STREAM_WINDOW))
        .congestion_controller_factory(Arc::new(PaceFactory(pace)))
        .build()
}

async fn bind_on(
    config: &Config,
    key: SecretKey,
    mode: NetworkMode,
    port: u16,
) -> EngineResult<Endpoint> {
    use iroh::endpoint::BindOpts;
    let bind_err = |e: String| EngineError::Bind(e);
    let builder = match mode {
        NetworkMode::LocalOnly => Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
            .map_err(|e| bind_err(e.to_string()))?,
        NetworkMode::Internet => {
            // N0 publishes only the relay URL (not IP addresses) to n0's
            // DNS, so contacts can find this device by its id.
            let mut b = Endpoint::builder(presets::N0)
                .clear_ip_transports()
                .bind_addr(std::net::SocketAddr::from(([0, 0, 0, 0], port)))
                .map_err(|e| bind_err(e.to_string()))?
                .bind_addr_with_opts(
                    std::net::SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, port)),
                    BindOpts::default().set_is_required(false),
                )
                .map_err(|e| bind_err(e.to_string()))?;
            if !config.discovery {
                b = b.clear_address_lookup();
            }
            if let Some(url) = &config.relay_url {
                let url: iroh::RelayUrl = url
                    .parse()
                    .map_err(|_| bind_err(format!("invalid relay_url {url:?} in config.toml")))?;
                b = b.relay_mode(RelayMode::Custom(RelayMap::from(url)));
            }
            b
        }
    };
    builder
        .transport_config(transport_config(Pace::new(config)))
        .secret_key(key)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .map_err(|e| bind_err(e.to_string()))
}

/// This device's address as given to contacts: relay URLs, plus direct
/// addresses when `include_ips` or when there is no relay.
pub(super) fn advertised_addr(inner: &Inner, include_ips: bool) -> EndpointAddr {
    let full = inner.endpoint.addr();
    let has_relay = full.relay_urls().next().is_some();
    let keep_ips = include_ips || !has_relay || inner.network == NetworkMode::LocalOnly;
    EndpointAddr::from_parts(
        full.id,
        full.addrs
            .into_iter()
            .filter(|a| keep_ips || matches!(a, TransportAddr::Relay(_))),
    )
}

/// Remembers a contact's address hints: the new ones first, then the
/// ones already known (at most 8 in total).
pub(super) fn store_addr(inner: &Inner, addr: &EndpointAddr) {
    if addr.addrs.is_empty() {
        return;
    }
    let node = addr.id.to_string();
    let mut addrs: Vec<TransportAddr> = addr.addrs.iter().cloned().collect();
    if let Some(old) = inner
        .db
        .contact_addr(&node)
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str::<EndpointAddr>(&j).ok())
        .filter(|a| a.id == addr.id)
    {
        for a in old.addrs {
            if !addrs.contains(&a) {
                addrs.push(a);
            }
        }
    }
    addrs.truncate(8);
    if let Ok(json) = serde_json::to_string(&EndpointAddr::from_parts(addr.id, addrs)) {
        let _ = inner.db.set_contact_addr(&node, &json);
    }
}

/// Remembers where an authenticated contact connected from.
fn learn_from_conn(inner: &Inner, conn: &Connection, remote: EndpointId) {
    let addrs: Vec<TransportAddr> = conn
        .paths()
        .iter()
        .map(|p| p.remote_addr().clone())
        .collect();
    if !addrs.is_empty() {
        store_addr(inner, &EndpointAddr::from_parts(remote, addrs));
    }
}

/// Failed attempts in a row per device. An offline contact is dialed every
/// [`PING_INTERVAL`], so only the first failure is logged as such; the rest
/// are debug lines, counted in the next "connected" line.
#[derive(Clone, Default)]
pub struct Unreachable(Arc<Mutex<HashMap<EndpointId, u32>>>);

impl Unreachable {
    /// Failures in a row so far.
    fn count(&self, peer: &EndpointId) -> u32 {
        let map = self.0.lock().unwrap_or_else(|p| p.into_inner());
        map.get(peer).copied().unwrap_or(0)
    }

    /// Adds one; true if it is the first.
    fn failed(&self, peer: EndpointId) -> bool {
        let mut map = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let n = map.entry(peer).or_insert(0);
        *n = n.saturating_add(1);
        *n == 1
    }

    /// Forgets them; returns how many there were.
    fn connected(&self, peer: &EndpointId) -> u32 {
        let mut map = self.0.lock().unwrap_or_else(|p| p.into_inner());
        map.remove(peer).unwrap_or(0)
    }
}

/// Logs how a connection attempt ended, also when it is dropped before it
/// finishes (for example by the caller's own timeout).
struct Attempt {
    peer: EndpointId,
    candidates: String,
    started: Instant,
    unreachable: Unreachable,
    done: bool,
}

impl Attempt {
    fn failed(&mut self, why: &str) {
        self.done = true;
        let peer = self.peer.fmt_short();
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let candidates = &self.candidates;
        if self.unreachable.failed(self.peer) {
            tracing::info!(
                %peer, elapsed_ms, %candidates,
                "could not connect: {why}; it is tried again, without logging each attempt"
            );
        } else {
            tracing::debug!(%peer, elapsed_ms, %candidates, "could not connect: {why}");
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if !self.done {
            self.failed("no answer in time");
        }
    }
}

/// Counts packets that look like a new connection but can't be decrypted.
/// They never reach the handshake: usually late or repeated packets of an
/// earlier attempt. Logged one by one they bury everything else, so there is
/// one line per [`Self::EVERY`], with where they came from.
#[derive(Default)]
struct Undecipherable {
    sources: BTreeMap<String, u32>,
    last: Option<Instant>,
}

impl Undecipherable {
    const EVERY: Duration = Duration::from_secs(60 * 60);
    /// Addresses named in a line; anyone can send these packets.
    const MAX_SOURCES: usize = 20;

    /// Returns the line to log, if it is time for one.
    fn add(&mut self, source: String, now: Instant) -> Option<String> {
        if self.sources.len() < Self::MAX_SOURCES || self.sources.contains_key(&source) {
            *self.sources.entry(source).or_insert(0) += 1;
        } else {
            *self.sources.entry("others".into()).or_insert(0) += 1;
        }
        if self
            .last
            .is_some_and(|t| now.duration_since(t) < Self::EVERY)
        {
            return None;
        }
        self.last = Some(now);
        let list: Vec<String> = std::mem::take(&mut self.sources)
            .into_iter()
            .map(|(from, n)| format!("{from} x{n}"))
            .collect();
        Some(list.join(", "))
    }
}

/// Who an incoming connection comes from, for the logs.
fn describe_incoming(addr: &iroh::endpoint::IncomingAddr) -> String {
    use iroh::endpoint::IncomingAddr;
    match addr {
        IncomingAddr::Ip(ip) => format!("ip {ip}"),
        IncomingAddr::Relay { url, endpoint_id } => format!(
            "relay {} (peer {})",
            url.host_str().unwrap_or("?"),
            endpoint_id.fmt_short()
        ),
        other => format!("{other:?}"),
    }
}

/// One address as `relay <host>` or `ip <addr>`, for the logs.
fn describe_addr(a: &TransportAddr) -> String {
    match a {
        TransportAddr::Relay(url) => format!("relay {}", url.host_str().unwrap_or("?")),
        TransportAddr::Ip(ip) => format!("ip {ip}"),
        other => format!("{other:?}"),
    }
}

fn describe_addrs<'a>(addrs: impl Iterator<Item = &'a TransportAddr>) -> String {
    let list: Vec<String> = addrs.map(describe_addr).collect();
    if list.is_empty() {
        "none (relying on discovery)".into()
    } else {
        list.join(", ")
    }
}

/// The open paths of a connection, the selected one marked with `*`.
fn describe_paths(conn: &Connection) -> String {
    let paths = conn.paths();
    let list: Vec<String> = paths
        .iter()
        .map(|p| {
            format!(
                "{}{}",
                if p.is_selected() { "*" } else { "" },
                describe_addr(p.remote_addr())
            )
        })
        .collect();
    if list.is_empty() {
        "none".into()
    } else {
        list.join(", ")
    }
}

/// Logs every path change of a connection until it closes: when a direct
/// path opens (hole punching worked), when the selected path switches, and
/// when paths close. `elapsed_ms` counts from the start of the connection.
/// Also tells `pace` which kind of network the selected path is on.
/// Once it closes, `inner.closed_tx` gets the peer checked.
fn watch_paths(inner: &Inner, conn: &Connection, pace: Arc<Pace>, direction: &'static str) {
    let endpoint = inner.endpoint.clone();
    let closed = inner.closed_tx.clone();
    let conn = conn.clone();
    let peer = conn.remote_id().fmt_short();
    tokio::spawn(async move {
        let started = Instant::now();
        let on_path = |remote: &TransportAddr| {
            let ours: Vec<IpAddr> = endpoint.addr().ip_addrs().map(|a| a.ip()).collect();
            let local = is_local_path(remote, &ours);
            pace.set_local(local);
            tracing::info!(
                %peer, direction, local_network = local,
                "congestion control: {}", pace.current().as_str()
            );
        };
        // Subscribe first, so a change in between isn't missed.
        let mut events = conn.path_events();
        let selected = conn
            .paths()
            .iter()
            .find(|p| p.is_selected())
            .map(|p| p.remote_addr().clone());
        if let Some(remote) = selected {
            on_path(&remote);
        }
        while let Some(event) = events.next().await {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            match event {
                PathEvent::Opened {
                    remote_addr,
                    local_addr,
                    ..
                } => tracing::info!(
                    %peer, direction, elapsed_ms, local = ?local_addr,
                    "path opened: {}", describe_addr(&remote_addr)
                ),
                PathEvent::Selected {
                    remote_addr,
                    local_addr,
                    ..
                } => {
                    tracing::info!(
                        %peer, direction, elapsed_ms, local = ?local_addr,
                        "path selected: {}", describe_addr(&remote_addr)
                    );
                    on_path(&remote_addr);
                }
                PathEvent::Closed { remote_addr, .. } => tracing::info!(
                    %peer, direction, elapsed_ms,
                    "path closed: {}", describe_addr(&remote_addr)
                ),
                PathEvent::Lagged { missed, .. } => {
                    tracing::debug!(%peer, direction, missed, "path events dropped")
                }
                _ => {}
            }
        }
        tracing::info!(
            %peer, direction,
            lifetime_s = started.elapsed().as_secs(),
            reason = ?conn.close_reason(),
            "connection closed"
        );
        let _ = closed.send(conn.remote_id());
    });
}

/// Whether two sets of addresses suggest devices on the same local
/// network: the same public IPv4 (same router), or private IPv4 addresses
/// in the same /24. A heuristic, used only to word a hint.
pub(super) fn same_network(ours: &[IpAddr], theirs: &[IpAddr]) -> bool {
    ours.iter().any(|a| {
        theirs.iter().any(|b| match (a, b) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                if a.is_loopback() || a.is_link_local() || a.is_unspecified() {
                    false
                } else if a.is_private() && b.is_private() {
                    a.octets()[..3] == b.octets()[..3]
                } else {
                    !a.is_private() && !b.is_private() && a == b
                }
            }
            _ => false,
        })
    })
}

/// Which path the connection is using right now.
/// Connection counters at the start of a file stream, so the log line at
/// its end can report what happened during that stream alone.
pub(super) struct StreamStats {
    started: Instant,
    conn: ConnectionStats,
}

impl StreamStats {
    pub(super) fn start(conn: &Connection) -> Self {
        Self {
            started: Instant::now(),
            conn: conn.stats(),
        }
    }

    /// Logs one line with the rate and what QUIC saw while the stream ran:
    /// round trip, congestion window, losses and ACKs. Enough to tell a
    /// lossy link from a slow disk or a congestion-limited sender.
    pub(super) fn log(
        &self,
        conn: &Connection,
        transfer: &str,
        role: &str,
        bytes: u64,
        outcome: &str,
    ) {
        let secs = self.started.elapsed().as_secs_f64();
        if secs <= 0.0 {
            return;
        }
        let now = conn.stats();
        let sent = now.sent_packets.saturating_sub(self.conn.sent_packets);
        let lost = now.lost_packets.saturating_sub(self.conn.lost_packets);
        let loss_pct = if sent > 0 {
            lost as f64 * 100.0 / sent as f64
        } else {
            0.0
        };
        let acks = |f: &FrameStats| f.acks + f.path_acks;
        let acks_tx = acks(&now.frame_tx).saturating_sub(acks(&self.conn.frame_tx));
        let acks_rx = acks(&now.frame_rx).saturating_sub(acks(&self.conn.frame_rx));
        let path = conn.paths().iter().find(|p| p.is_selected()).map(|p| {
            (
                matches!(p.remote_addr(), TransportAddr::Relay(_)),
                p.stats(),
            )
        });
        let kind = match &path {
            Some((true, _)) => "relay",
            Some((false, _)) => "direct",
            None => "unknown",
        };
        let p = path.map(|(_, s)| s).unwrap_or_default();
        tracing::info!(
            transfer,
            role,
            path = kind,
            "stream {outcome}: {} in {secs:.1}s ({:.1} MB/s); rtt {} ms, cwnd {} KiB, \
             bandwidth estimate {}, mtu {}; packets sent {sent}, lost {lost} ({loss_pct:.2}%), \
             congestion events {} (spurious {}); acks sent {acks_tx}, received {acks_rx}",
            crate::types::format_bytes(bytes),
            bytes as f64 / secs / 1e6,
            p.rtt.as_millis(),
            p.cwnd / 1024,
            p.bandwidth_estimate
                .map(|b| format!("{:.1} MB/s", b as f64 / 8e6))
                .unwrap_or_else(|| "n/a".into()),
            p.current_mtu,
            p.congestion_events,
            p.spurious_congestion_events,
        );
    }
}

fn conn_info(conn: &Connection) -> Option<ConnInfo> {
    let paths = conn.paths();
    let selected = paths.iter().find(|p| p.is_selected())?;
    Some(match selected.remote_addr() {
        TransportAddr::Relay(url) => ConnInfo {
            kind: ConnKind::Relay,
            relay: url.host_str().map(str::to_owned),
            same_network: false,
        },
        _ => ConnInfo {
            kind: ConnKind::Direct,
            relay: None,
            same_network: false,
        },
    })
}

impl Inner {
    /// Which path the connection is using right now.
    pub(super) fn conn_info(&self, conn: &Connection) -> Option<ConnInfo> {
        let mut info = conn_info(conn)?;
        if self
            .pretend_relay
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            info.kind = ConnKind::Relay;
            info.relay = Some("relay.example.com".into());
        }
        Some(info)
    }

    /// Whether the contact `peer` seems to be on this device's local
    /// network, going by the addresses of both devices.
    pub(super) fn peer_on_same_network(&self, peer: &str) -> bool {
        let Some(theirs) = self
            .db
            .contact_addr(peer)
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str::<EndpointAddr>(&j).ok())
        else {
            return false;
        };
        let theirs: Vec<IpAddr> = theirs.ip_addrs().map(|a| a.ip()).collect();
        let ours: Vec<IpAddr> = self.endpoint.addr().ip_addrs().map(|a| a.ip()).collect();
        same_network(&ours, &theirs)
    }

    /// Returns a cached connection to `peer` or opens a new one.
    pub(super) async fn connect(&self, peer: EndpointId) -> Result<Connection, NetError> {
        {
            let conns = self.conns.lock().await;
            if let Some(c) = conns.get(&peer)
                && c.close_reason().is_none()
            {
                return Ok(c.clone());
            }
        }
        let addr = self
            .db
            .contact_addr(&peer.to_string())
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<EndpointAddr>(&json).ok())
            .filter(|a| a.id == peer)
            .unwrap_or_else(|| EndpointAddr::new(peer));
        self.connect_addr(addr).await
    }

    pub(super) async fn connect_addr(&self, addr: EndpointAddr) -> Result<Connection, NetError> {
        let peer = addr.id;
        let candidates = describe_addrs(addr.addrs.iter());
        if self.unreachable.count(&peer) == 0 {
            tracing::info!(peer = %peer.fmt_short(), %candidates, "connecting");
        } else {
            tracing::debug!(peer = %peer.fmt_short(), %candidates, "connecting");
        }
        let pace = Pace::new(&self.config());
        let started = Instant::now();
        let mut attempt = Attempt {
            peer,
            candidates,
            started,
            unreachable: self.unreachable.clone(),
            done: false,
        };
        let result = tokio::time::timeout(CONNECT_TIMEOUT, async {
            let opts = ConnectOptions::new().with_transport_config(transport_config(pace.clone()));
            self.endpoint
                .connect_with_opts(addr, ALPN, opts)
                .await
                .map_err(|e| e.to_string())?
                .await
                .map_err(|e| e.to_string())
        })
        .await;
        let conn = match result {
            Ok(Ok(conn)) => conn,
            Ok(Err(e)) => {
                attempt.failed(&e);
                return Err(NetError::Connect(e.to_string()));
            }
            Err(_) => {
                attempt.failed("timed out");
                return Err(NetError::Connect("timed out".into()));
            }
        };
        attempt.done = true;
        tracing::info!(
            peer = %peer.fmt_short(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            paths = %describe_paths(&conn),
            failed_attempts_before = self.unreachable.connected(&peer),
            "connected"
        );
        watch_paths(self, &conn, pace, "outgoing");
        self.conns.lock().await.insert(peer, conn.clone());
        Ok(conn)
    }

    /// Sends one request on a new stream and reads the response header.
    /// Returns the receive side for responses followed by raw bytes.
    pub(super) async fn open_request(
        &self,
        conn: &Connection,
        req: &PeerRequest,
    ) -> Result<(PeerResponse, RecvStream), NetError> {
        let exchange = async {
            let (mut send, mut recv) = conn
                .open_bi()
                .await
                .map_err(|e| NetError::Connect(e.to_string()))?;
            write_msg(&mut send, req).await?;
            let _ = send.finish();
            let env = read_msg::<_, PeerResponse>(&mut recv).await?;
            Ok::<_, NetError>((env, recv))
        };
        // A connection whose peer vanished can stay open for a while;
        // don't wait on it forever.
        let (env, recv) = tokio::time::timeout(ANSWER_TIMEOUT, exchange)
            .await
            .map_err(|_| NetError::Connect("no answer".into()))??;
        if env.v != PROTOCOL_VERSION {
            return Err(WireError::Incompatible {
                peer: env.v,
                ours: PROTOCOL_VERSION,
            }
            .into());
        }
        match env.body {
            PeerResponse::Error { code, message } => {
                if code == ErrorCode::IncompatibleVersion {
                    return Err(NetError::Remote {
                        code,
                        message: format!(
                            "the other device runs an incompatible version of Gigapair ({message}); update both devices to the same version"
                        ),
                    });
                }
                Err(NetError::Remote { code, message })
            }
            body => Ok((body, recv)),
        }
    }

    /// Connects to `peer` and makes one request.
    pub(super) async fn request(
        &self,
        peer: EndpointId,
        req: &PeerRequest,
    ) -> Result<PeerResponse, NetError> {
        let conn = self.connect(peer).await?;
        match self.open_request(&conn, req).await {
            // A cached connection may have died silently: retry once fresh.
            Err(NetError::Connect(_) | NetError::Wire(WireError::Io(_))) => {
                self.forget_conn(peer, &conn).await;
                let conn = self.connect(peer).await?;
                match self.open_request(&conn, req).await {
                    Ok((r, _)) => Ok(r),
                    Err(e) => {
                        if !matches!(e, NetError::Remote { .. }) {
                            self.forget_conn(peer, &conn).await;
                        }
                        Err(e)
                    }
                }
            }
            other => Ok(other?.0),
        }
    }

    /// Stops reusing `failed` so the next attempt dials again. Only that
    /// connection is dropped from the cache: another task may already have
    /// replaced it with a working one. It isn't closed either, since a slow
    /// answer doesn't mean the transfers sharing it are dead; it closes once
    /// the last task using it lets go.
    pub(super) async fn forget_conn(&self, peer: EndpointId, failed: &Connection) {
        let mut conns = self.conns.lock().await;
        if conns
            .get(&peer)
            .is_some_and(|c| c.stable_id() == failed.stable_id())
        {
            conns.remove(&peer);
        }
    }

    /// Sends a request in the background, retrying for about a minute.
    pub(super) fn notify_peer(self: &Arc<Self>, peer: String, req: PeerRequest) {
        let inner = self.clone();
        tokio::spawn(async move {
            let Ok(peer_id) = peer.parse::<EndpointId>() else {
                return;
            };
            let mut delay = Duration::from_secs(1);
            for _ in 0..7 {
                match inner.request(peer_id, &req).await {
                    Ok(_) => return,
                    Err(NetError::Remote { .. }) => return,
                    Err(e) => tracing::debug!("notify {peer} failed: {e}"),
                }
                tokio::select! {
                    _ = inner.shutdown.cancelled() => return,
                    _ = tokio::time::sleep(delay) => {}
                }
                delay *= 2;
            }
        });
    }
}

pub(super) async fn accept_loop(inner: Arc<Inner>) {
    let undecipherable = Arc::new(Mutex::new(Undecipherable::default()));
    loop {
        let incoming = tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            inc = inner.endpoint.accept() => inc,
        };
        let Some(incoming) = incoming else { return };
        let inner = inner.clone();
        let undecipherable = undecipherable.clone();
        tokio::spawn(async move {
            let pace = Pace::new(&inner.config());
            let config = inner
                .endpoint
                .create_server_config_builder(vec![ALPN.to_vec()])
                .set_transport_config(transport_config(pace.clone()))
                .build();
            let from = describe_incoming(&incoming.remote_addr());
            let accepting = match incoming.accept_with(Arc::new(config)) {
                Ok(a) => a,
                Err(e) => {
                    tracing::debug!(%from, "incoming connection refused: {e}");
                    let line = undecipherable
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .add(from, Instant::now());
                    if let Some(sources) = line {
                        tracing::info!(
                            %sources,
                            "ignored packets that aren't a valid new connection \
                             (harmless; logged at most once an hour)"
                        );
                    }
                    return;
                }
            };
            let started = Instant::now();
            match accepting.await {
                Ok(conn) => {
                    tracing::info!(
                        peer = %conn.remote_id().fmt_short(),
                        elapsed_ms = started.elapsed().as_millis() as u64,
                        paths = %describe_paths(&conn),
                        "accepted connection"
                    );
                    watch_paths(&inner, &conn, pace, "incoming");
                    handle_conn(inner, conn).await
                }
                Err(e) => tracing::info!(
                    %from,
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "incoming connection failed: {e}"
                ),
            }
        });
    }
}

async fn handle_conn(inner: Arc<Inner>, conn: Connection) {
    let remote = conn.remote_id();
    loop {
        let (send, recv) = tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            s = conn.accept_bi() => match s {
                Ok(s) => s,
                Err(_) => return,
            },
        };
        let inner = inner.clone();
        let conn = conn.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_stream(&inner, &conn, remote, send, recv).await {
                tracing::debug!(peer = %remote.fmt_short(), "request failed: {e}");
            }
        });
    }
}

async fn reply(send: &mut SendStream, resp: &PeerResponse) -> Result<(), NetError> {
    write_msg(send, resp).await?;
    let _ = send.finish();
    Ok(())
}

async fn handle_stream(
    inner: &Arc<Inner>,
    conn: &Connection,
    remote: EndpointId,
    mut send: SendStream,
    mut recv: RecvStream,
) -> Result<(), NetError> {
    // Anyone who knows this node id can connect. Until the sender is known
    // to be a contact, accept only small messages, and don't let a stalled
    // stream hold its buffer.
    let max = if inner.is_contact(&remote) {
        MAX_MESSAGE
    } else {
        MAX_STRANGER_MESSAGE
    };
    let read = tokio::time::timeout(
        ANSWER_TIMEOUT,
        read_msg_max::<_, PeerRequest>(&mut recv, max),
    )
    .await
    .map_err(|_| NetError::Connect("the request did not arrive in time".into()))?;
    let env = match read {
        Ok(env) => env,
        Err(WireError::Incompatible { .. }) => {
            return reply(
                &mut send,
                &PeerResponse::error(
                    ErrorCode::IncompatibleVersion,
                    format!("this device speaks protocol {PROTOCOL_VERSION}"),
                ),
            )
            .await;
        }
        Err(e) => return Err(e.into()),
    };
    if env.v != PROTOCOL_VERSION {
        return reply(
            &mut send,
            &PeerResponse::error(
                ErrorCode::IncompatibleVersion,
                format!("this device speaks protocol {PROTOCOL_VERSION}"),
            ),
        )
        .await;
    }

    let peer = remote.to_string();
    let resp = match env.body {
        PeerRequest::Pair {
            secret,
            device_name,
            addr,
        } => pair::handle_pair(inner, remote, &secret, &device_name, addr),
        PeerRequest::Unpair => pair::handle_unpair(inner, remote),
        _ if !inner.is_contact(&remote) => PeerResponse::error(
            ErrorCode::NotPaired,
            "this device is not paired with you; pair again to send files",
        ),
        PeerRequest::Ping { addr } => {
            learn_from_conn(inner, conn, remote);
            if let Some(addr) = addr.filter(|a| a.id == remote) {
                store_addr(inner, &addr);
            }
            inner.set_online(&peer, true);
            inner.wake_peer(&peer);
            PeerResponse::Pong {
                device_name: inner.device_name(),
            }
        }
        PeerRequest::Offer(offer) => {
            learn_from_conn(inner, conn, remote);
            inner.set_online(&peer, true);
            recv::handle_offer(inner, remote, offer)
        }
        PeerRequest::Decision {
            transfer_id,
            accepted,
            reason,
        } => send::handle_decision(inner, &peer, &transfer_id, accepted, reason),
        PeerRequest::Notice {
            transfer_id,
            notice,
        } => {
            if send::owns(inner, &peer, &transfer_id) {
                send::handle_notice(inner, &transfer_id, notice)
            } else if recv::owns(inner, &peer, &transfer_id) {
                recv::handle_notice(inner, &transfer_id, notice)
            } else {
                PeerResponse::error(ErrorCode::UnknownTransfer, "unknown transfer")
            }
        }
        PeerRequest::GetHashes { transfer_id, file } => {
            return send::serve_hashes(inner, &peer, &transfer_id, file, &mut send).await;
        }
        PeerRequest::Get {
            transfer_id,
            file,
            start_block,
        } => {
            inner.set_online(&peer, true);
            return send::serve_get(inner, conn, &peer, &transfer_id, file, start_block, send)
                .await;
        }
    };
    reply(&mut send, &resp).await
}

/// Pings every contact periodically to show who is online, and wakes
/// waiting transfers when a contact comes back. A contact whose connection
/// closed is checked right away.
pub(super) async fn ping_loop(
    inner: Arc<Inner>,
    mut closed: tokio::sync::mpsc::UnboundedReceiver<EndpointId>,
) {
    // Let the endpoint find its relay first.
    tokio::select! {
        _ = inner.shutdown.cancelled() => return,
        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
    }
    let mut every = tokio::time::interval(PING_INTERVAL);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            _ = every.tick() => {
                for c in inner.db.contacts().unwrap_or_default() {
                    if let Ok(id) = c.node_id.parse::<EndpointId>() {
                        tokio::spawn(ping(inner.clone(), id, PING_TIMEOUT));
                    }
                }
            }
            Some(id) = closed.recv() => {
                let inner = inner.clone();
                tokio::spawn(async move {
                    // Both devices may be replacing the connection.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if inner.is_online(&id.to_string()) && inner.is_contact(&id) {
                        ping(inner, id, RECHECK_TIMEOUT).await;
                    }
                });
            }
        }
    }
}

/// Asks one contact whether it's there and records the answer.
async fn ping(inner: Arc<Inner>, id: EndpointId, timeout: Duration) {
    let req = PeerRequest::Ping {
        addr: Some(advertised_addr(&inner, true)),
    };
    let ok = matches!(
        tokio::time::timeout(timeout, inner.request(id, &req)).await,
        Ok(Ok(PeerResponse::Pong { .. }))
    );
    if inner.shutdown.is_cancelled() {
        return;
    }
    let node = id.to_string();
    let was = inner.is_online(&node);
    if ok != was {
        tracing::info!(
            peer = %id.fmt_short(),
            "contact is now {}",
            if ok { "online" } else { "offline" }
        );
    }
    inner.set_online(&node, ok);
    if ok && !was {
        inner.wake_peer(&node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undecipherable_packets_are_summed_up_hourly() {
        let mut u = Undecipherable::default();
        let t = Instant::now();
        let min = |n: u64| t + Duration::from_secs(n * 60);
        assert_eq!(u.add("a".into(), min(0)).as_deref(), Some("a x1"));
        assert_eq!(u.add("a".into(), min(1)), None);
        assert_eq!(u.add("b".into(), min(2)), None);
        assert_eq!(u.add("a".into(), min(61)).as_deref(), Some("a x2, b x1"));
        // Not even a flood from many addresses grows without limit.
        for i in 0..1000 {
            assert_eq!(u.add(format!("x{i}"), min(62)), None);
        }
        assert!(u.sources.len() <= Undecipherable::MAX_SOURCES + 1);
    }

    #[test]
    fn only_the_first_failure_in_a_row_stands_out() {
        let peer = SecretKey::from_bytes(&[7; 32]).public();
        let u = Unreachable::default();
        assert!(u.failed(peer));
        assert!(!u.failed(peer));
        assert_eq!(u.connected(&peer), 2);
        assert!(u.failed(peer), "offline again");
    }

    fn ips(list: &[&str]) -> Vec<IpAddr> {
        list.iter().map(|s| s.parse().unwrap()).collect()
    }

    #[test]
    fn same_public_ip_means_same_router() {
        assert!(same_network(
            &ips(&["192.168.1.96", "201.246.111.173"]),
            &ips(&["192.168.1.93", "201.246.111.173"]),
        ));
    }

    #[test]
    fn same_private_subnet_means_same_network() {
        assert!(same_network(
            &ips(&["192.168.1.96"]),
            &ips(&["192.168.1.93"])
        ));
    }

    #[test]
    fn different_networks_are_not_matched() {
        // Same private range by coincidence, different /24 and public IPs.
        assert!(!same_network(
            &ips(&["192.168.1.96", "201.246.111.173"]),
            &ips(&["192.168.0.12", "190.20.30.40"]),
        ));
        // A private address never equals a public one.
        assert!(!same_network(&ips(&["10.0.0.5"]), &ips(&["8.8.8.8"])));
        // Loopback and link-local don't count.
        assert!(!same_network(&ips(&["127.0.0.1"]), &ips(&["127.0.0.1"])));
        assert!(!same_network(
            &ips(&["169.254.86.55"]),
            &ips(&["169.254.86.56"])
        ));
        assert!(!same_network(&[], &ips(&["192.168.1.1"])));
    }
}
