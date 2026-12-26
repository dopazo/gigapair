//! Congestion control chosen by network: one algorithm while a connection
//! runs over the local network and another over the internet or a relay.

use std::any::Any;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iroh::TransportAddr;
use noq_proto::RttEstimator;
use noq_proto::congestion::{
    Bbr3Config, Controller, ControllerFactory, ControllerMetrics, CubicConfig,
};

use crate::config::{Config, Congestion};

/// The algorithms of one connection and which network it is on. Starts as
/// internet until the first path is known.
#[derive(Debug)]
pub(super) struct Pace {
    local: Congestion,
    internet: Congestion,
    on_local: AtomicBool,
}

impl Pace {
    pub(super) fn new(config: &Config) -> Arc<Self> {
        Arc::new(Self {
            local: config.congestion_local,
            internet: config.congestion_internet,
            on_local: AtomicBool::new(false),
        })
    }

    /// Notes the network of the path in use; the connection's controllers
    /// follow on their next packet.
    pub(super) fn set_local(&self, local: bool) {
        self.on_local.store(local, Ordering::Relaxed);
    }

    pub(super) fn current(&self) -> Congestion {
        if self.on_local.load(Ordering::Relaxed) {
            self.local
        } else {
            self.internet
        }
    }
}

/// Whether a path to `remote` stays on this device's local network, given
/// this device's own addresses. Unsure cases count as internet.
pub(super) fn is_local_path(remote: &TransportAddr, ours: &[IpAddr]) -> bool {
    let TransportAddr::Ip(remote) = remote else {
        return false;
    };
    match remote.ip().to_canonical() {
        IpAddr::V4(ip) if ip.is_loopback() || ip.is_link_local() => true,
        IpAddr::V6(ip) if ip.is_loopback() || ip.is_unicast_link_local() => true,
        ip @ IpAddr::V4(_) => super::net::same_network(ours, &[ip]),
        // The same /64 is the same link.
        IpAddr::V6(ip) => ours
            .iter()
            .any(|a| matches!(a, IpAddr::V6(a) if a.segments()[..4] == ip.segments()[..4])),
    }
}

fn build(algorithm: Congestion, now: Instant, mtu: u16) -> Box<dyn Controller> {
    match algorithm {
        Congestion::Cubic => Arc::new(CubicConfig::default()).build(now, mtu),
        Congestion::Bbr => Arc::new(Bbr3Config::default()).build(now, mtu),
    }
}

/// Builds the controllers of one connection (QUIC keeps one per path).
pub(super) struct PaceFactory(pub(super) Arc<Pace>);

impl ControllerFactory for PaceFactory {
    fn build(self: Arc<Self>, now: Instant, current_mtu: u16) -> Box<dyn Controller> {
        let algorithm = self.0.current();
        Box::new(PaceController {
            pace: self.0.clone(),
            algorithm,
            mtu: current_mtu,
            ack_frequency: None,
            inner: build(algorithm, now, current_mtu),
        })
    }
}

/// Passes everything to the current algorithm, starting a new one when the
/// connection moves to the other kind of network.
#[derive(Debug)]
struct PaceController {
    pace: Arc<Pace>,
    algorithm: Congestion,
    mtu: u16,
    ack_frequency: Option<(u64, Duration)>,
    inner: Box<dyn Controller>,
}

impl PaceController {
    fn follow_network(&mut self, now: Instant) {
        let wanted = self.pace.current();
        if wanted != self.algorithm {
            self.algorithm = wanted;
            self.inner = build(wanted, now, self.mtu);
            if let Some((threshold, delay)) = self.ack_frequency {
                self.inner.on_ack_frequency_update(threshold, delay);
            }
        }
    }
}

impl Controller for PaceController {
    fn on_sent(&mut self, now: Instant, bytes: u64, largest_pn: u64) {
        self.inner.on_sent(now, bytes, largest_pn);
    }

    fn on_packet_sent(&mut self, now: Instant, bytes: u16, pn: u64) {
        self.follow_network(now);
        self.inner.on_packet_sent(now, bytes, pn);
    }

    fn on_cwnd_limited(&mut self) {
        self.inner.on_cwnd_limited();
    }

    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        pn: u64,
        app_limited: bool,
        rtt: &RttEstimator,
    ) {
        self.inner.on_ack(now, sent, bytes, pn, app_limited, rtt);
    }

    fn on_end_acks(
        &mut self,
        now: Instant,
        in_flight: u64,
        app_limited: bool,
        largest_packet_num_acked: Option<u64>,
    ) {
        self.inner
            .on_end_acks(now, in_flight, app_limited, largest_packet_num_acked);
    }

    fn on_congestion_event(
        &mut self,
        now: Instant,
        sent: Instant,
        is_persistent_congestion: bool,
        is_ecn: bool,
        lost_bytes: u64,
        largest_lost_pn: u64,
    ) {
        self.inner.on_congestion_event(
            now,
            sent,
            is_persistent_congestion,
            is_ecn,
            lost_bytes,
            largest_lost_pn,
        );
    }

    fn on_packet_lost(&mut self, lost_bytes: u16, pn: u64, now: Instant) {
        self.inner.on_packet_lost(lost_bytes, pn, now);
    }

    fn on_spurious_congestion_event(&mut self) {
        self.inner.on_spurious_congestion_event();
    }

    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.mtu = new_mtu;
        self.inner.on_mtu_update(new_mtu);
    }

    fn on_ack_frequency_update(
        &mut self,
        ack_eliciting_threshold: u64,
        requested_max_ack_delay: Duration,
    ) {
        self.ack_frequency = Some((ack_eliciting_threshold, requested_max_ack_delay));
        self.inner
            .on_ack_frequency_update(ack_eliciting_threshold, requested_max_ack_delay);
    }

    fn window(&self) -> u64 {
        self.inner.window()
    }

    fn metrics(&self) -> ControllerMetrics {
        self.inner.metrics()
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            pace: self.pace.clone(),
            algorithm: self.algorithm,
            mtu: self.mtu,
            ack_frequency: self.ack_frequency,
            inner: self.inner.clone_box(),
        })
    }

    fn initial_window(&self) -> u64 {
        self.inner.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self.inner.into_any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_paths() {
        let ours: Vec<IpAddr> = ["192.168.1.96", "201.246.111.173", "2800:300:1:2::5"]
            .iter()
            .map(|s| s.parse().unwrap())
            .collect();
        let local = |a: &str| is_local_path(&TransportAddr::Ip(a.parse().unwrap()), &ours);
        assert!(local("192.168.1.93:4000"));
        assert!(local("[::ffff:192.168.1.93]:4000"));
        assert!(local("127.0.0.1:4000"));
        assert!(local("[fe80::1]:4000"));
        assert!(local("[2800:300:1:2::9]:4000"));
        assert!(!local("192.168.0.93:4000"));
        assert!(!local("190.20.30.40:4000"));
        assert!(!local("[2800:300:1:3::9]:4000"));
        let relay = TransportAddr::Relay("https://relay.example.com".parse().unwrap());
        assert!(!is_local_path(&relay, &ours));
    }

    #[test]
    fn controller_follows_the_network() {
        let pace = Pace::new(&Config {
            congestion_internet: Congestion::Bbr,
            ..Config::default()
        });
        let now = Instant::now();
        let mut c = Arc::new(PaceFactory(pace.clone())).build(now, 1200);
        // Only BBR sets its own pacing rate.
        let is_bbr = |c: &dyn Controller| c.metrics().pacing_rate.is_some();
        assert!(is_bbr(&*c), "internet until a path is known");
        c.on_packet_sent(now, 1200, 1);
        pace.set_local(true);
        c.on_packet_sent(now, 1200, 2);
        assert!(!is_bbr(&*c), "cubic on the local network");
        // Packets sent under the previous algorithm may still be lost.
        c.on_packet_lost(1200, 1, now);
        c.on_congestion_event(now, now, false, false, 1200, 1);
        pace.set_local(false);
        c.on_packet_sent(now, 1200, 3);
        assert!(is_bbr(&*c));
        c.on_packet_lost(1200, 2, now);
        assert!(c.window() > 0);
    }
}
