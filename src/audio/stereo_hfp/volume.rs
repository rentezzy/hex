//! Keeps the listener's volume and balance through a Stereo HFP switch.
//!
//! bluetoothd brings each profile up at the level it cached for it, so
//! entering call audio can blast or mute the headset and leaving it can skew
//! left and right. Before an engage the A2DP level is saved per channel. Once
//! the headset reports the new profile, that level is written back and
//! re-asserted for a moment, as long as only bluetoothd moved it: a change
//! outside the first [`SPIKE_WINDOW`] that is neither near silent nor a level
//! bluetoothd already pushed is the user's, and stops the re-asserting. A
//! level the user set in call audio carries over to A2DP on release, even
//! silence. While Hex's own Mute or Lower audio holds the output, the guard
//! neither writes nor reads that level as the user's.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use objc2_core_audio::AudioObjectID;

/// Re-assert points after the headset reports Stereo HFP.
const ENTRY_TICKS: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_millis(600),
    Duration::from_millis(950),
];
/// Re-assert points after the headset reports A2DP again.
const RELEASE_TICKS: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(150),
    Duration::from_millis(450),
    Duration::from_millis(900),
];
/// Any change this soon after the first look at the new profile is bluetoothd.
const SPIKE_WINDOW: Duration = Duration::from_millis(400);
/// Levels at or below this while entering call audio are bluetoothd's
/// stale cache, never the user's.
const STALE_CEILING: f32 = 0.06;
/// A level quieter than this is left over from a switch and never saved.
const MINIMUM_RESTORABLE: f32 = 0.02;
const MATCH_TOLERANCE: f32 = 0.01;
/// How far the call-audio level must move before it counts as the user's.
const USER_CHANGE: f32 = 0.025;

/// The headset's output volume, behind a seam so the guard can be tested
/// without hardware.
pub(super) trait Volumes {
    /// Whether Hex's own Mute or Lower audio holds the output's level.
    fn held_by_hex(&self) -> bool;
    fn elements(&self, output: AudioObjectID) -> Vec<u32>;
    fn get(&self, output: AudioObjectID, element: u32) -> Option<f32>;
    fn set(&self, output: AudioObjectID, element: u32, volume: f32);
    fn profile(&self, output: AudioObjectID) -> Option<u32>;
}

/// One volume per output channel (left and right, or the main element).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Levels(Vec<(u32, f32)>);

impl Levels {
    fn read(volumes: &impl Volumes, output: AudioObjectID) -> Option<Self> {
        let levels: Vec<(u32, f32)> = volumes
            .elements(output)
            .into_iter()
            .filter_map(|element| volumes.get(output, element).map(|level| (element, level)))
            .collect();
        (!levels.is_empty()).then_some(Self(levels))
    }

    fn write(&self, volumes: &impl Volumes, output: AudioObjectID) {
        for &(element, level) in &self.0 {
            volumes.set(output, element, level);
        }
    }

    fn loudest(&self) -> f32 {
        self.0.iter().map(|&(_, level)| level).fold(0.0, f32::max)
    }

    /// The levels of `current` that are off this target.
    fn off_target(&self, current: &Self) -> Vec<f32> {
        current
            .0
            .iter()
            .filter(|&&(element, level)| {
                self.0
                    .iter()
                    .find(|&&(target, _)| target == element)
                    .is_none_or(|&(_, target)| (level - target).abs() > MATCH_TOLERANCE)
            })
            .map(|&(_, level)| level)
            .collect()
    }

    fn moved_from(&self, other: &Self, by: f32) -> bool {
        self.0.iter().any(|&(element, level)| {
            other
                .0
                .iter()
                .find(|&&(theirs, _)| theirs == element)
                .is_some_and(|&(_, theirs)| (level - theirs).abs() > by)
        })
    }
}

struct Restore {
    output: AudioObjectID,
    target: Levels,
    profile: u32,
    started: Instant,
    first_seen: Option<Instant>,
    stale: Vec<f32>,
    ticks: VecDeque<Duration>,
    entry: bool,
}

#[derive(Default)]
pub(super) struct Guard {
    /// The last audible A2DP level, by headset.
    saved: HashMap<AudioObjectID, Levels>,
    /// The Stereo HFP level once an entry settled, by headset.
    settled: HashMap<AudioObjectID, Levels>,
    restore: Option<Restore>,
}

impl Guard {
    /// Before `btfo = 1`: saves the A2DP level, unless it is a near-silent
    /// leftover.
    pub(super) fn before_entry(&mut self, volumes: &impl Volumes, output: AudioObjectID) {
        self.restore.take_if(|restore| restore.output == output);
        self.settled.remove(&output);
        if volumes.held_by_hex() || volumes.profile(output) != Some(super::hardware::A2DP) {
            return;
        }
        if let Some(levels) = Levels::read(volumes, output)
            && levels.loudest() >= MINIMUM_RESTORABLE
        {
            self.saved.insert(output, levels);
        }
    }

    /// Once the headset reports Stereo HFP: puts the saved level back.
    pub(super) fn after_entry(
        &mut self,
        volumes: &impl Volumes,
        output: AudioObjectID,
        now: Instant,
    ) {
        let Some(target) = self.saved_for(output) else {
            return;
        };
        self.begin(output, target, super::hardware::SCO, ENTRY_TICKS, true, now);
        self.tick(volumes, now);
    }

    /// Before `btfo = 0`: the level A2DP should come back at, which is the
    /// user's call-audio level when they changed it, else the saved one. The
    /// settled level stays until the release lands, so a retried release
    /// still sees a change the user made in between.
    pub(super) fn before_release(
        &mut self,
        volumes: &impl Volumes,
        output: AudioObjectID,
    ) -> Option<Levels> {
        let entering = self
            .restore
            .take_if(|restore| restore.output == output)
            .is_some_and(|restore| restore.entry);
        let saved = self.saved_for(output);
        if entering
            || volumes.held_by_hex()
            || volumes.profile(output) != Some(super::hardware::SCO)
        {
            return saved;
        }
        let Some(current) = Levels::read(volumes, output) else {
            return saved;
        };
        let Some(settled) = self.settled.get(&output) else {
            return saved;
        };
        if current.moved_from(settled, USER_CHANGE) {
            // A level the user turned down to silence still carries over,
            // but is never saved for the next entry.
            if current.loudest() >= MINIMUM_RESTORABLE {
                self.saved.insert(output, current.clone());
            }
            return Some(current);
        }
        saved
    }

    /// Once the headset reports A2DP again: puts `target` back.
    pub(super) fn after_release(
        &mut self,
        volumes: &impl Volumes,
        output: AudioObjectID,
        target: Option<Levels>,
        now: Instant,
    ) {
        self.settled.remove(&output);
        let Some(target) = target else {
            return;
        };
        self.begin(
            output,
            target,
            super::hardware::A2DP,
            RELEASE_TICKS,
            false,
            now,
        );
        self.tick(volumes, now);
    }

    /// When the next re-assert is due.
    pub(super) fn next_tick(&self) -> Option<Instant> {
        self.restore
            .as_ref()
            .and_then(|restore| restore.ticks.front().map(|&at| restore.started + at))
    }

    /// Runs every re-assert that is due by `now`.
    pub(super) fn tick(&mut self, volumes: &impl Volumes, now: Instant) {
        while let Some(due) = self.next_tick()
            && due <= now
        {
            let Some(restore) = self.restore.as_mut() else {
                return;
            };
            restore.ticks.pop_front();
            let user_took_over = !reassert(restore, volumes, now);
            let finished = restore.ticks.is_empty();
            if user_took_over || finished {
                let restore = self.restore.take();
                // A level the user set during the switch differs from the
                // one Hex restored, so it carries over to A2DP on release.
                if let Some(restore) = restore.filter(|restore| restore.entry) {
                    let settled = if user_took_over {
                        Some(restore.target)
                    } else if !volumes.held_by_hex()
                        && volumes.profile(restore.output) == Some(super::hardware::SCO)
                    {
                        Levels::read(volumes, restore.output)
                    } else {
                        None
                    };
                    match settled {
                        Some(levels) => self.settled.insert(restore.output, levels),
                        None => self.settled.remove(&restore.output),
                    };
                }
                return;
            }
        }
    }

    /// The headset went away: forget its state.
    pub(super) fn forget(&mut self, output: AudioObjectID) {
        self.restore.take_if(|restore| restore.output == output);
        self.settled.remove(&output);
    }

    fn saved_for(&self, output: AudioObjectID) -> Option<Levels> {
        self.saved.get(&output).cloned()
    }

    fn begin(
        &mut self,
        output: AudioObjectID,
        target: Levels,
        profile: u32,
        ticks: [Duration; 4],
        entry: bool,
        now: Instant,
    ) {
        self.restore = Some(Restore {
            output,
            target,
            profile,
            started: now,
            first_seen: None,
            stale: Vec::new(),
            ticks: ticks.into(),
            entry,
        });
    }
}

/// One re-assert. Returns false once the user has taken over the volume.
fn reassert(restore: &mut Restore, volumes: &impl Volumes, now: Instant) -> bool {
    if volumes.held_by_hex() || volumes.profile(restore.output) != Some(restore.profile) {
        return true;
    }
    let Some(current) = Levels::read(volumes, restore.output) else {
        return true;
    };
    let off = restore.target.off_target(&current);
    let Some(first_seen) = restore.first_seen else {
        restore.first_seen = Some(now);
        if !off.is_empty() {
            tracing::debug!(
                target = restore.target.loudest(),
                cached = current.loudest(),
                "restoring the headset's volume over bluetoothd's cached level"
            );
            restore.target.write(volumes, restore.output);
        }
        restore.stale = off;
        return true;
    };
    if off.is_empty() {
        return true;
    }
    let in_window = now.saturating_duration_since(first_seen) <= SPIKE_WINDOW;
    // Only entering call audio brings up bluetoothd's near-silent cache.
    // Leaving it does not, so silence then is the user muting.
    let bluetoothd = off.iter().all(|&level| {
        (restore.entry && level <= STALE_CEILING)
            || restore
                .stale
                .iter()
                .any(|&stale| (stale - level).abs() <= MATCH_TOLERANCE)
    });
    if in_window || bluetoothd {
        if in_window {
            restore.stale.extend(off);
        }
        restore.target.write(volumes, restore.output);
        return true;
    }
    tracing::debug!("the headset's volume was changed by hand; leaving it");
    false
}

/// The headset's real output volume, through CoreAudio.
pub(super) struct HeadsetVolumes;

impl Volumes for HeadsetVolumes {
    fn held_by_hex(&self) -> bool {
        crate::audio::recording_environment::output_level_held()
    }
    fn elements(&self, output: AudioObjectID) -> Vec<u32> {
        super::hardware::volume_elements(output)
    }
    fn get(&self, output: AudioObjectID, element: u32) -> Option<f32> {
        super::hardware::channel_volume(output, element)
    }
    fn set(&self, output: AudioObjectID, element: u32, volume: f32) {
        super::hardware::set_channel_volume(output, element, volume);
    }
    fn profile(&self, output: AudioObjectID) -> Option<u32> {
        super::hardware::profile(output)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::super::hardware::{A2DP, SCO};
    use super::*;

    const HEADSET: AudioObjectID = 42;

    #[derive(Default)]
    struct Fake {
        levels: RefCell<HashMap<u32, f32>>,
        profile: RefCell<u32>,
        writes: RefCell<usize>,
        held: RefCell<bool>,
    }

    impl Fake {
        fn new(profile: u32, left: f32, right: f32) -> Self {
            let fake = Self::default();
            *fake.profile.borrow_mut() = profile;
            fake.levels.borrow_mut().extend([(1, left), (2, right)]);
            fake
        }

        fn push(&self, profile: u32, left: f32, right: f32) {
            *self.profile.borrow_mut() = profile;
            self.levels.borrow_mut().extend([(1, left), (2, right)]);
        }

        fn level(&self) -> (f32, f32) {
            let levels = self.levels.borrow();
            (levels[&1], levels[&2])
        }
    }

    impl Volumes for Fake {
        fn held_by_hex(&self) -> bool {
            *self.held.borrow()
        }
        fn elements(&self, _: AudioObjectID) -> Vec<u32> {
            vec![1, 2]
        }
        fn get(&self, _: AudioObjectID, element: u32) -> Option<f32> {
            self.levels.borrow().get(&element).copied()
        }
        fn set(&self, _: AudioObjectID, element: u32, volume: f32) {
            *self.writes.borrow_mut() += 1;
            self.levels.borrow_mut().insert(element, volume);
        }
        fn profile(&self, _: AudioObjectID) -> Option<u32> {
            Some(*self.profile.borrow())
        }
    }

    fn run_ticks(guard: &mut Guard, fake: &Fake, start: Instant) {
        while let Some(due) = guard.next_tick() {
            guard.tick(fake, due.max(start));
        }
    }

    #[test]
    fn entry_restores_the_a2dp_level_and_balance_over_bluetoothds_cached_one() {
        let fake = Fake::new(A2DP, 0.5, 0.4);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(SCO, 0.9, 0.9);
        let now = Instant::now();
        guard.after_entry(&fake, HEADSET, now);
        assert_eq!(fake.level(), (0.5, 0.4));
        fake.push(SCO, 0.9, 0.9);
        guard.tick(&fake, now + Duration::from_millis(250));
        assert_eq!(fake.level(), (0.5, 0.4));
        run_ticks(&mut guard, &fake, now);
        assert_eq!(
            guard.settled.get(&HEADSET),
            Some(&Levels(vec![(1, 0.5), (2, 0.4)]))
        );
    }

    #[test]
    fn a_change_by_hand_after_the_spike_window_is_left_alone_and_carried_to_a2dp() {
        let fake = Fake::new(A2DP, 0.5, 0.5);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(SCO, 0.5, 0.5);
        let now = Instant::now();
        guard.after_entry(&fake, HEADSET, now);
        fake.push(SCO, 0.3, 0.3);
        guard.tick(&fake, now + Duration::from_millis(600));
        assert_eq!(fake.level(), (0.3, 0.3));
        assert!(guard.next_tick().is_none());

        let target = guard.before_release(&fake, HEADSET);
        assert_eq!(target, Some(Levels(vec![(1, 0.3), (2, 0.3)])));
    }

    #[test]
    fn a_near_silent_push_after_the_window_is_still_bluetoothd() {
        let fake = Fake::new(A2DP, 0.5, 0.5);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(SCO, 0.5, 0.5);
        let now = Instant::now();
        guard.after_entry(&fake, HEADSET, now);
        fake.push(SCO, 0.0, 0.0);
        guard.tick(&fake, now + Duration::from_millis(600));
        assert_eq!(fake.level(), (0.5, 0.5));
    }

    #[test]
    fn release_restores_the_saved_level_once_a2dp_is_back() {
        let fake = Fake::new(A2DP, 0.6, 0.6);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(SCO, 0.6, 0.6);
        let now = Instant::now();
        guard.after_entry(&fake, HEADSET, now);
        run_ticks(&mut guard, &fake, now);

        let target = guard.before_release(&fake, HEADSET);
        fake.push(A2DP, 1.0, 0.2);
        guard.after_release(&fake, HEADSET, target, now);
        assert_eq!(fake.level(), (0.6, 0.6));
    }

    #[test]
    fn a_near_silent_a2dp_level_is_never_saved() {
        let fake = Fake::new(A2DP, 0.6, 0.6);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(A2DP, 0.01, 0.01);
        guard.before_entry(&fake, HEADSET);
        assert_eq!(
            guard.saved_for(HEADSET),
            Some(Levels(vec![(1, 0.6), (2, 0.6)]))
        );
    }

    #[test]
    fn nothing_is_written_while_the_headset_has_not_switched_yet() {
        let fake = Fake::new(A2DP, 0.5, 0.5);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(A2DP, 0.8, 0.8);
        let writes = *fake.writes.borrow();
        guard.after_entry(&fake, HEADSET, Instant::now());
        assert_eq!(*fake.writes.borrow(), writes);
    }

    #[test]
    fn hex_muting_or_ducking_the_output_is_neither_fought_nor_carried_to_a2dp() {
        let fake = Fake::new(A2DP, 0.8, 0.8);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(SCO, 0.8, 0.8);
        let now = Instant::now();
        guard.after_entry(&fake, HEADSET, now);
        *fake.held.borrow_mut() = true;
        fake.push(SCO, 0.0, 0.0);
        run_ticks(&mut guard, &fake, now);
        assert_eq!(fake.level(), (0.0, 0.0));

        fake.push(SCO, 0.16, 0.16);
        let target = guard.before_release(&fake, HEADSET);
        assert_eq!(target, Some(Levels(vec![(1, 0.8), (2, 0.8)])));
    }

    #[test]
    fn muting_by_hand_in_call_audio_carries_silence_to_a2dp() {
        let fake = Fake::new(A2DP, 0.5, 0.5);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(SCO, 0.5, 0.5);
        let now = Instant::now();
        guard.after_entry(&fake, HEADSET, now);
        run_ticks(&mut guard, &fake, now);

        fake.push(SCO, 0.0, 0.0);
        let target = guard.before_release(&fake, HEADSET);
        assert_eq!(target, Some(Levels(vec![(1, 0.0), (2, 0.0)])));
        assert_eq!(
            guard.saved_for(HEADSET),
            Some(Levels(vec![(1, 0.5), (2, 0.5)]))
        );
    }

    #[test]
    fn muting_by_hand_just_after_release_is_left_alone() {
        let fake = Fake::new(A2DP, 0.6, 0.6);
        let mut guard = Guard::default();
        let now = Instant::now();
        guard.after_release(&fake, HEADSET, Some(Levels(vec![(1, 0.6), (2, 0.6)])), now);
        fake.push(A2DP, 0.0, 0.0);
        guard.tick(&fake, now + Duration::from_millis(450));
        assert_eq!(fake.level(), (0.0, 0.0));
        assert!(guard.next_tick().is_none());
    }

    #[test]
    fn a_retried_release_still_sees_the_users_call_audio_level() {
        let fake = Fake::new(A2DP, 0.5, 0.5);
        let mut guard = Guard::default();
        guard.before_entry(&fake, HEADSET);
        fake.push(SCO, 0.5, 0.5);
        let now = Instant::now();
        guard.after_entry(&fake, HEADSET, now);
        run_ticks(&mut guard, &fake, now);

        assert_eq!(
            guard.before_release(&fake, HEADSET),
            Some(Levels(vec![(1, 0.5), (2, 0.5)]))
        );
        fake.push(SCO, 0.3, 0.3);
        assert_eq!(
            guard.before_release(&fake, HEADSET),
            Some(Levels(vec![(1, 0.3), (2, 0.3)]))
        );
    }
}
