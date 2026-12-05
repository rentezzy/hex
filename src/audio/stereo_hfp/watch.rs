//! The Stereo HFP worker's watch over engaged and waiting headsets: their
//! settled rate, a periodic audit, reopens at the next pause, and the live
//! status it publishes.

use std::time::Instant;

use super::status::{Live, set_status};
use super::{
    AUDIT, HIGH_STEREO, LOW_STEREO, LOW_STEREO_RECOVERIES, OUTPUT_IDLE_SETTLE, REOPEN_ASKS,
    REOPEN_SPACING, SCO, Worker, hardware, is_low_stereo, may_reopen,
};

impl Worker {
    /// Reads the settled sample rate of each headset whose check is due.
    pub(super) fn check_rates(&mut self, now: Instant) {
        for (&output, engaged) in &mut self.engaged {
            while engaged.rate_checks.front().is_some_and(|&at| at <= now) {
                engaged.rate_checks.pop_front();
                if hardware::profile(output) != Some(SCO) {
                    engaged.rate = 0.0;
                    continue;
                }
                let rate = hardware::sample_rate(output).unwrap_or_default();
                engaged.rate = rate;
                let mut low = is_low_stereo(rate);
                let tried = self.recoveries.get(&output).copied().unwrap_or(0);
                if !low {
                    self.recoveries.remove(&output);
                } else if tried >= LOW_STEREO_RECOVERIES {
                    tracing::info!(
                        sample_rate = rate,
                        "the headset settled in 24 kHz again; leaving it there"
                    );
                    low = false;
                } else if !engaged.low_stereo {
                    tracing::info!(
                        sample_rate = rate,
                        "the headset settled in 24 kHz; switching it again at the next pause"
                    );
                }
                engaged.low_stereo = low;
                if low {
                    self.low_stereo.entry(output).or_default();
                } else {
                    self.low_stereo.remove(&output);
                }
            }
        }
    }

    /// Asks open inputs to reopen once a watched headset's playback has
    /// paused long enough, so the next engage writes `btfo = 1` on idle
    /// output: for a headset waiting for a pause, the first switch; for one
    /// stuck in 24 kHz, `0 -> 1` again.
    pub(super) fn watch(&mut self, now: Instant) {
        if !crate::app_settings::airpods_high_quality() {
            self.waiting.clear();
            for engaged in self.engaged.values_mut() {
                engaged.low_stereo = false;
            }
        }
        let engaged = &self.engaged;
        self.low_stereo.retain(|output, _| {
            engaged
                .get(output)
                .is_some_and(|engaged| engaged.low_stereo)
        });
        let mut reopen = false;
        let mut asked = Vec::new();
        let asks = &self.asks;
        for (&output, watched) in self.waiting.iter_mut().chain(self.low_stereo.iter_mut()) {
            if watched.blocked {
                if !hardware::stereo_hfp_allowed(output) {
                    continue;
                }
                tracing::info!("macOS allows Stereo HFP for the headset again");
                watched.blocked = false;
            }
            if !hardware::is_alive(output) || hardware::is_running(output) {
                watched.idle_since = None;
                continue;
            }
            let idle_since = *watched.idle_since.get_or_insert(now);
            let (count, last) = asks
                .get(&output)
                .copied()
                .map_or((0, None), |(count, at)| (count, Some(at)));
            if now.saturating_duration_since(idle_since) >= OUTPUT_IDLE_SETTLE
                && count < REOPEN_ASKS
                && last.is_none_or(|at| now.saturating_duration_since(at) >= REOPEN_SPACING)
                && may_reopen()
            {
                watched.idle_since = None;
                asked.push(output);
                reopen = true;
            }
        }
        // Entries stay: an input's waiting hold removes its own when it
        // closes, and the ask count keeps a headset that never switches from
        // being reopened forever.
        self.waiting.retain(|&output, _| hardware::is_alive(output));
        // A warm headset stuck in 24 kHz has no stream to reopen: its keeper
        // and hold go, and it switches again on idle output.
        for &output in &asked {
            if self.low_stereo.contains_key(&output) && self.recycle_warm(output) {
                tracing::info!("playback paused; switching the warm headset to 48 kHz again");
            }
        }
        for &output in &asked {
            let ask = self.asks.entry(output).or_insert((0, now));
            *ask = (ask.0 + 1, now);
            if self.low_stereo.contains_key(&output) {
                *self.recoveries.entry(output).or_insert(0) += 1;
            }
        }
        if reopen {
            tracing::info!("playback paused; reopening the headset to switch it to 48 kHz");
            crate::audio::notify_input_route_changed();
        }
    }

    pub(super) fn publish_status(&self) {
        self.publish_warm_outputs();
        *LOW_STEREO.lock().unwrap_or_else(|error| error.into_inner()) =
            self.low_stereo.keys().copied().collect();
        let active = self
            .engaged
            .values()
            .map(|engaged| engaged.rate)
            .filter(|&rate| rate >= HIGH_STEREO)
            .reduce(f64::max);
        let settled_low = self
            .engaged
            .values()
            .any(|engaged| is_low_stereo(engaged.rate));
        let mono = self
            .engaged
            .values()
            .any(|engaged| engaged.rate > 0.0 && engaged.rate <= 16_000.0);
        set_status(if let Some(rate) = active {
            Live::Active(rate)
        } else if settled_low {
            Live::LowStereo
        } else if mono
            || self.waiting.values().any(|watched| watched.blocked)
            || self.warm.values().any(super::warm::Warm::blocked)
        {
            Live::Blocked
        } else if !self.waiting.is_empty() || self.warm.values().any(super::warm::Warm::pending) {
            Live::WaitingForPlayback
        } else {
            Live::Idle
        });
    }

    /// Reads each engaged headset's profile and rate again every few
    /// seconds, so a headset macOS takes out of Stereo HFP, or that drops
    /// in rate, never stays shown as active.
    pub(super) fn audit(&mut self, now: Instant) {
        if self.engaged.is_empty() && self.warm.is_empty() {
            self.next_audit = None;
            return;
        }
        if self.next_audit.is_some_and(|at| at > now) {
            return;
        }
        self.next_audit = Some(now + AUDIT);
        self.audit_warm();
        for (&output, engaged) in &mut self.engaged {
            engaged.rate = if hardware::profile(output) == Some(SCO) {
                hardware::sample_rate(output).unwrap_or_default()
            } else {
                0.0
            };
        }
    }
}
