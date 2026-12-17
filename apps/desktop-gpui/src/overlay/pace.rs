//! The test pattern's motion and the frame pacing report.

use std::time::Duration;

/// Where the sweeping bar is: driven by time, not frame count, so a dropped frame shows as a jump.
pub fn sweep(elapsed: Duration, width: f32, speed: f32) -> f32 {
    if width <= 0. {
        return 0.;
    }
    (elapsed.as_secs_f32() * speed).rem_euclid(width)
}

/// Frame intervals summed up against the display's refresh interval.
#[derive(Debug, PartialEq)]
pub struct Report {
    pub frames: usize,
    pub median: Duration,
    pub p99: Duration,
    /// Intervals longer than one and a half refreshes, so at least one refresh had no new frame.
    pub late: usize,
}

impl Report {
    pub fn of(intervals: &mut [Duration], refresh: Duration) -> Option<Self> {
        intervals.sort_unstable();
        let last = intervals.len().checked_sub(1)?;
        let late_after = refresh + refresh / 2;
        Some(Self {
            frames: intervals.len(),
            median: *intervals.get(last / 2)?,
            p99: *intervals.get(last * 99 / 100)?,
            late: intervals
                .iter()
                .filter(|interval| **interval > late_after)
                .count(),
        })
    }

    pub fn late_share(&self) -> f64 {
        let count = |n: usize| u32::try_from(n).map_or(f64::from(u32::MAX), f64::from);
        count(self.late) / count(self.frames)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::overlay::pace::{Report, sweep};

    const PRO_MOTION: Duration = Duration::from_micros(8_333);

    #[test]
    fn the_bar_moves_with_time_and_wraps_at_the_edge() {
        assert_eq!(sweep(Duration::ZERO, 1000., 600.), 0.);
        assert_eq!(sweep(Duration::from_millis(500), 1000., 600.), 300.);
        assert_eq!(sweep(Duration::from_secs(2), 1000., 600.), 200.);
        assert_eq!(sweep(Duration::from_secs(2), 0., 600.), 0.);
    }

    #[test]
    fn a_steady_display_has_its_refresh_as_median_and_no_late_frames() {
        let mut intervals = vec![PRO_MOTION; 1200];
        let report = Report::of(&mut intervals, PRO_MOTION);
        assert_eq!(
            report,
            Some(Report {
                frames: 1200,
                median: PRO_MOTION,
                p99: PRO_MOTION,
                late: 0,
            })
        );
    }

    #[test]
    fn a_skipped_refresh_counts_as_late_and_reaches_the_p99() {
        let mut intervals = vec![PRO_MOTION; 95];
        intervals.extend([PRO_MOTION * 2; 5]);
        let report = Report::of(&mut intervals, PRO_MOTION);
        assert_eq!(report.as_ref().map(|report| report.late), Some(5));
        assert_eq!(
            report.as_ref().map(|report| report.p99),
            Some(PRO_MOTION * 2)
        );
        assert_eq!(
            report.as_ref().map(|report| report.median),
            Some(PRO_MOTION)
        );
        assert_eq!(report.map(|report| report.late_share()), Some(0.05));
    }

    #[test]
    fn a_frame_just_past_the_refresh_is_not_late() {
        let mut intervals = vec![PRO_MOTION + PRO_MOTION / 3];
        assert_eq!(
            Report::of(&mut intervals, PRO_MOTION).map(|report| report.late),
            Some(0)
        );
    }

    #[test]
    fn no_frames_make_no_report() {
        assert_eq!(Report::of(&mut [], PRO_MOTION), None);
    }
}
