//! The test pattern's motion.

use std::time::Duration;

/// Where the sweeping bar is: driven by time, not frame count, so a dropped frame shows as a jump.
pub fn sweep(elapsed: Duration, width: f32, speed: f32) -> f32 {
    if width <= 0. {
        return 0.;
    }
    (elapsed.as_secs_f32() * speed).rem_euclid(width)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::overlay::pattern::sweep;

    #[test]
    fn the_bar_moves_with_time_and_wraps_at_the_edge() {
        assert_eq!(sweep(Duration::ZERO, 1000., 600.), 0.);
        assert_eq!(sweep(Duration::from_millis(500), 1000., 600.), 300.);
        assert_eq!(sweep(Duration::from_secs(2), 1000., 600.), 200.);
        assert_eq!(sweep(Duration::from_secs(2), 0., 600.), 0.);
    }
}
