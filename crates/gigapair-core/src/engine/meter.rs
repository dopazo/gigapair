//! What a transfer's speed looked like: now, at its best and on average,
//! and the last minutes second by second for a graph.
//!
//! Only time spent moving data counts. Waiting for an answer, a pause or a
//! contact that went offline doesn't lower the average; a stall while the
//! transfer is running does. Totals are saved with the transfer, so they
//! survive restarts and stay in the history.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::types::TransferStats;

/// Seconds shown in the graph.
pub(crate) const SAMPLES: usize = 60;

/// A stop shorter than this (between two files of a folder) is part of the
/// transfer's work, not a wait.
const GRACE: Duration = Duration::from_secs(2);

/// The peak is the best average over this many seconds: a single second is
/// mostly noise and full send buffers.
const PEAK_WINDOW: usize = 3;

/// The time left is estimated from this many seconds, so it doesn't jump
/// with every change of speed.
const ETA_WINDOW: usize = 15;

/// Totals as stored in the database.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MeterTotals {
    pub active_ms: u64,
    pub moved_bytes: u64,
    pub peak_bps: u64,
}

#[derive(Default)]
pub(crate) struct Meter {
    /// Moving data since then.
    running: Option<Instant>,
    stopped: Option<Instant>,
    active: Duration,
    moved: u64,
    peak: u64,
    /// Last value of the transfer's progress counter.
    last_done: Option<u64>,
    last_tick: Option<(Instant, u64)>,
    samples: VecDeque<u64>,
    /// Samples since the last start. The first is skipped for the peak: it
    /// holds what went into the send buffers at once.
    fresh: usize,
}

impl Meter {
    pub fn restore(t: MeterTotals) -> Self {
        Self {
            active: Duration::from_millis(t.active_ms),
            moved: t.moved_bytes,
            peak: t.peak_bps,
            ..Self::default()
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The transfer moves data from now on; `done` is its progress counter,
    /// if known.
    pub fn start(&mut self, done: Option<u64>, now: Instant) {
        if self.running.is_some() {
            return;
        }
        let gap = self
            .stopped
            .take()
            .filter(|t| now.saturating_duration_since(*t) < GRACE);
        self.running = Some(gap.unwrap_or(now));
        if gap.is_none() {
            self.fresh = 0;
            self.last_tick = Some((now, self.moved));
        }
        if done.is_some() {
            self.last_done = done;
        }
    }

    /// `waiting`: a pause or an end, so the time until the next start never
    /// counts.
    pub fn stop(&mut self, waiting: bool, now: Instant) {
        if let Some(since) = self.running.take() {
            self.active += now.saturating_duration_since(since);
            self.stopped = Some(now);
        }
        if waiting {
            self.stopped = None;
        }
    }

    /// The progress counter changed. Going back (resuming from a
    /// checkpoint) isn't data moved.
    pub fn record(&mut self, done: u64) {
        if !self.is_running() {
            return;
        }
        if let Some(last) = self.last_done {
            self.moved += done.saturating_sub(last);
        }
        self.last_done = Some(done);
    }

    /// Takes a sample; called about once a second while running.
    pub fn tick(&mut self, now: Instant) {
        if !self.is_running() {
            return;
        }
        let (at, moved) = self.last_tick.unwrap_or((now, self.moved));
        let dt = now.saturating_duration_since(at).as_secs_f64();
        if dt < 0.5 {
            return;
        }
        let rate = (self.moved.saturating_sub(moved) as f64 / dt) as u64;
        self.last_tick = Some((now, self.moved));
        if self.samples.len() == SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(rate);
        self.fresh += 1;
        if self.fresh > PEAK_WINDOW {
            self.peak = self.peak.max(self.recent(PEAK_WINDOW));
        }
    }

    fn recent(&self, n: usize) -> u64 {
        let n = n.min(self.samples.len());
        if n == 0 {
            return 0;
        }
        self.samples.iter().rev().take(n).sum::<u64>() / n as u64
    }

    /// The rate to estimate the time left with. `None` right after a start.
    pub fn eta_rate(&self) -> Option<u64> {
        // Without the first sample, as for the peak.
        let n = self.fresh.saturating_sub(1).min(ETA_WINDOW);
        (n > 0).then(|| self.recent(n))
    }

    pub fn samples(&self) -> Vec<u64> {
        self.samples.iter().copied().collect()
    }

    pub fn totals(&self, now: Instant) -> MeterTotals {
        let active = self.active
            + self
                .running
                .map(|t| now.saturating_duration_since(t))
                .unwrap_or_default();
        MeterTotals {
            active_ms: active.as_millis() as u64,
            moved_bytes: self.moved,
            peak_bps: self.peak,
        }
    }
}

impl MeterTotals {
    /// `None` when no data moved: rejected, or from before this was
    /// measured.
    pub fn stats(self) -> Option<TransferStats> {
        if self.active_ms == 0 || self.moved_bytes == 0 {
            return None;
        }
        let avg = (self.moved_bytes as f64 * 1000.0 / self.active_ms as f64) as u64;
        Some(TransferStats {
            avg_bps: avg,
            // A transfer too short to sample was at its average all along.
            peak_bps: self.peak_bps.max(avg),
            active_ms: self.active_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    /// Runs `rates` (bytes per second), one second each.
    fn run(m: &mut Meter, now: &mut Instant, done: &mut u64, rates: &[u64]) {
        for r in rates {
            *now += S;
            *done += r;
            m.record(*done);
            m.tick(*now);
        }
    }

    #[test]
    fn average_peak_and_samples() {
        let (mut m, mut now, mut done) = (Meter::default(), Instant::now(), 0);
        m.start(Some(0), now);
        run(
            &mut m,
            &mut now,
            &mut done,
            &[900, 100, 100, 100, 200, 200, 200, 0],
        );
        let s = m.totals(now).stats().unwrap();
        assert_eq!(s.avg_bps, 1800 / 8);
        // Not the 900 of the first second, nor any single second.
        assert_eq!(s.peak_bps.max(200), s.peak_bps);
        assert_eq!(m.totals(now).peak_bps, 200);
        assert_eq!(s.active_ms, 8000);
        assert_eq!(m.samples().last(), Some(&0));
        assert_eq!(m.eta_rate(), Some(900 / 7));
    }

    #[test]
    fn waits_do_not_count_but_short_gaps_do() {
        let (mut m, mut now, mut done) = (Meter::default(), Instant::now(), 0);
        m.start(Some(0), now);
        run(&mut m, &mut now, &mut done, &[100, 100]);
        // Between two files.
        m.stop(false, now);
        now += S;
        m.start(None, now);
        assert_eq!(m.totals(now).active_ms, 3000);
        // Waiting for a contact.
        m.stop(false, now);
        now += S * 60;
        m.start(None, now);
        assert_eq!(m.totals(now).active_ms, 3000);
        // A pause, however short.
        m.stop(true, now);
        now += S;
        m.start(None, now);
        assert_eq!(m.totals(now).active_ms, 3000);
        assert_eq!(m.totals(now).moved_bytes, 200);
    }

    #[test]
    fn resuming_counts_only_new_data() {
        let now = Instant::now();
        let mut m = Meter::restore(MeterTotals {
            active_ms: 1000,
            moved_bytes: 500,
            peak_bps: 500,
        });
        // The counter is unknown after a service restart.
        m.start(None, now);
        m.record(500);
        m.record(700);
        // Back to an earlier checkpoint: sent again, so moved again.
        m.record(600);
        m.record(700);
        let t = m.totals(now + S);
        assert_eq!((t.moved_bytes, t.active_ms), (800, 2000));
    }

    #[test]
    fn nothing_moved_has_no_stats() {
        assert_eq!(MeterTotals::default().stats(), None);
        let mut m = Meter::default();
        m.record(100);
        assert_eq!(m.totals(Instant::now()).stats(), None);
    }

    #[test]
    fn graph_keeps_the_last_minute() {
        let (mut m, mut now, mut done) = (Meter::default(), Instant::now(), 0);
        m.start(Some(0), now);
        run(&mut m, &mut now, &mut done, &[1; SAMPLES + 5]);
        assert_eq!(m.samples().len(), SAMPLES);
    }
}
