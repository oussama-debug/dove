use std::io;
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dove_contract::live::Frame;
use dove_eyes::frames::FrameSink;
use screencapturekit::cg::CGRect;
use screencapturekit::cm::{CMSampleBuffer, CMSampleBufferExt};

use crate::frames::encode::Encoder;
use crate::frames::handoff::{Newest, Slot, Wait};
use crate::frames::stream::Shown;
use crate::frames::{Wake, everything, ours};

/// A change smaller than this share of the display waits for `QUIET` after the last frame.
const SMALL_SHARE: f64 = 0.002;
/// A small change is still shown this long after the last frame, so slow changes are seen.
const QUIET: Duration = Duration::from_secs(2);
/// Until our app is left out of a display's stream, its worker asks the system's list of windows
/// at most this often.
const LISTING_EVERY: Duration = Duration::from_millis(500);

/// A picture the system took, waiting to become a frame.
#[derive(Debug)]
pub(crate) struct Sample {
    pub(crate) sample: CMSampleBuffer,
    pub(crate) change: Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) taken: Instant,
    pub(crate) small: bool,
}

/// A newer picture shows everything an older one did, so it is small only if both changes were.
impl Newest for Change {
    fn over(self, older: Self) -> Self {
        Self {
            taken: self.taken,
            small: self.small && older.small,
        }
    }
}

impl Newest for Sample {
    fn over(self, older: Self) -> Self {
        Self {
            sample: self.sample,
            change: self.change.over(older.change),
        }
    }
}

/// True when the changed regions, in output pixels, cover less than `SMALL_SHARE` of the picture.
/// Unknown regions count as a large change.
pub(crate) fn small(dirty: Option<&[CGRect]>, width_px: u32, height_px: u32) -> bool {
    let Some(dirty) = dirty else {
        return false;
    };
    let changed: f64 = dirty
        .iter()
        .map(|rect| rect.size.width.max(0.0) * rect.size.height.max(0.0))
        .sum();
    changed < f64::from(width_px) * f64::from(height_px) * SMALL_SHARE
}

/// When a picture may become a frame: `None` for now, or the end of the quiet time a small change
/// waits for.
fn due(change: Change, last_given: Option<Instant>, now: Instant) -> Option<Instant> {
    if !change.small {
        return None;
    }
    let due = last_given?.checked_add(QUIET)?;
    (due > now).then_some(due)
}

/// When the system's list may next be asked: `None` for now, or `LISTING_EVERY` after the last time.
fn listing_due(last_listed: Option<Instant>, now: Instant) -> Option<Instant> {
    let due = last_listed?.checked_add(LISTING_EVERY)?;
    (due > now).then_some(due)
}

/// True when the picture was taken after our app was left out of the stream.
fn kept_out(excluded: Option<Instant>, taken: Instant) -> bool {
    excluded.is_some_and(|since| since <= taken)
}

/// What one display's worker needs: the pictures it takes, where frames go, and when our app was
/// left out of its stream.
#[derive(Debug)]
pub(crate) struct Work {
    pub(crate) slot: Arc<Slot<Sample>>,
    pub(crate) shown: Shown,
    pub(crate) sink: FrameSink,
    pub(crate) excluded: Arc<OnceLock<Instant>>,
    pub(crate) wake: Sender<Wake>,
}

pub(crate) fn develop(work: Work) -> io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("dove-frames".to_owned())
        .spawn(move || {
            let mut encoder = Encoder::default();
            let mut last_given = None;
            let mut last_listed = None;
            while let Some(sample) = next(&work.slot, last_given) {
                let Some(Sample { sample, change }) = work.free_of_ours(sample, &mut last_listed)
                else {
                    continue;
                };
                let image = sample.cg_image();
                drop(sample);
                let Some(encoded) = image.ok().and_then(|image| encoder.encode(&image)) else {
                    continue;
                };
                work.sink.give(Frame {
                    display: work.shown.id,
                    number: 0,
                    taken: change.taken,
                    area: work.shown.area,
                    width_px: encoded.width_px,
                    height_px: encoded.height_px,
                    jpeg: encoded.jpeg,
                });
                last_given = Some(Instant::now());
            }
        })
}

/// The next picture to turn into a frame. A small change waits out the quiet time, unless a newer
/// picture comes first and takes its place.
fn next(slot: &Slot<Sample>, last_given: Option<Instant>) -> Option<Sample> {
    let mut sample = slot.take()?;
    while let Some(due) = due(sample.change, last_given, Instant::now()) {
        match slot.take_until(due) {
            Wait::Newer(newer) => sample = newer.over(sample),
            Wait::Due => break,
            Wait::Closed => return None,
        }
    }
    Some(sample)
}

impl Work {
    /// Our app may open its first window before its stream leaves it out. Until then a picture
    /// is checked against the system's list, at most once every `LISTING_EVERY`, a newer picture
    /// taking the place of one waiting for its turn. A picture is dropped once our app is in the
    /// list, or when the list cannot be read.
    fn free_of_ours(
        &self,
        mut sample: Sample,
        last_listed: &mut Option<Instant>,
    ) -> Option<Sample> {
        while !kept_out(self.excluded.get().copied(), sample.change.taken) {
            let Some(due) = listing_due(*last_listed, Instant::now()) else {
                *last_listed = Some(Instant::now());
                return self.unlisted(sample);
            };
            match self.slot.take_until(due) {
                Wait::Newer(newer) => sample = newer.over(sample),
                Wait::Due => {}
                Wait::Closed => return None,
            }
        }
        Some(sample)
    }

    fn unlisted(&self, sample: Sample) -> Option<Sample> {
        match everything().map(|content| ours(&content).is_some()) {
            Ok(false) => Some(sample),
            Ok(true) => {
                // The keeper is gone only while filming ends.
                match self.wake.send(Wake::Relist) {
                    Ok(()) | Err(_) => {}
                }
                None
            }
            Err(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use screencapturekit::cg::CGRect;

    use crate::frames::develop::{Change, LISTING_EVERY, QUIET, due, kept_out, listing_due, small};
    use crate::frames::handoff::Newest;

    fn change(small: bool) -> Change {
        Change {
            taken: Instant::now(),
            small,
        }
    }

    #[test]
    fn a_change_under_the_share_is_small() {
        let tick = [CGRect::new(10.0, 10.0, 16.0, 16.0)];
        assert!(small(Some(&tick), 1440, 900));
        let pair = [
            CGRect::new(0.0, 0.0, 40.0, 40.0),
            CGRect::new(100.0, 0.0, 40.0, 40.0),
        ];
        assert!(!small(Some(&pair), 1440, 900));
        assert!(!small(
            Some(&[CGRect::new(0.0, 0.0, 1440.0, 900.0)]),
            1440,
            900
        ));
    }

    #[test]
    fn no_changed_region_is_small_and_unknown_regions_are_not() {
        assert!(small(Some(&[]), 1440, 900));
        assert!(!small(None, 1440, 900));
    }

    #[test]
    fn a_large_change_never_waits() {
        let now = Instant::now();
        assert_eq!(due(change(false), Some(now), now), None);
    }

    #[test]
    fn a_small_change_waits_out_the_quiet_time_after_the_last_frame() {
        let now = Instant::now();
        let last = now.checked_sub(Duration::from_millis(500)).unwrap_or(now);
        assert_eq!(due(change(true), Some(last), now), last.checked_add(QUIET));
    }

    #[test]
    fn a_small_change_goes_at_once_after_a_quiet_time_or_as_the_first_frame() {
        let now = Instant::now();
        let long_ago = now.checked_sub(QUIET * 2).unwrap_or(now);
        assert_eq!(due(change(true), Some(long_ago), now), None);
        assert_eq!(due(change(true), None, now), None);
    }

    #[test]
    fn a_newer_picture_over_a_large_change_counts_as_large() {
        assert!(!change(true).over(change(false)).small);
        assert!(!change(false).over(change(true)).small);
        assert!(change(true).over(change(true)).small);
    }

    #[test]
    fn a_newer_picture_keeps_its_own_time() {
        let older = change(true);
        let newer = Change {
            taken: older.taken + Duration::from_millis(500),
            small: true,
        };
        assert_eq!(newer.over(older).taken, newer.taken);
    }

    #[test]
    fn the_list_of_windows_is_asked_at_most_once_in_each_stretch() {
        let now = Instant::now();
        assert_eq!(listing_due(None, now), None);
        let just = now.checked_sub(Duration::from_millis(100)).unwrap_or(now);
        assert_eq!(
            listing_due(Some(just), now),
            just.checked_add(LISTING_EVERY)
        );
        let long_ago = now.checked_sub(LISTING_EVERY).unwrap_or(now);
        assert_eq!(listing_due(Some(long_ago), now), None);
    }

    #[test]
    fn only_a_picture_taken_after_our_app_was_left_out_is_free_of_it() {
        let since = Instant::now();
        let after = since + Duration::from_millis(10);
        let before = since
            .checked_sub(Duration::from_millis(10))
            .unwrap_or(since);
        assert!(kept_out(Some(since), after));
        assert!(kept_out(Some(since), since));
        assert!(!kept_out(Some(since), before));
        assert!(!kept_out(None, after));
    }
}
