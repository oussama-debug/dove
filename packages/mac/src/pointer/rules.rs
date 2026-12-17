use std::time::Duration;

use dove_agent::ports::ActError;
use dove_contract::value::{Point, Rect};

/// Closer than this to where we pressed, the pointer has not moved: points are rounded on the way.
const STILL_PT: f64 = 1.0;
/// How long after the person's own input the pointer stays theirs.
const PERSON_HOLDS: Duration = Duration::from_millis(1500);
/// Our own events reach the system's count of input a little after we send them.
const OURS_SLACK: Duration = Duration::from_millis(100);

/// Whether the latest input, `since_input` ago, is the person's and recent. It is ours when we
/// sent something at about that time or after, `since_ours` ago.
pub(crate) fn person_acting(since_input: Duration, since_ours: Option<Duration>) -> bool {
    since_input < PERSON_HOLDS
        && since_ours.is_none_or(|ours| ours > since_input.saturating_add(OURS_SLACK))
}

/// What the system's hit test found at a point: whose it is, and the frame of the window it is in,
/// when it is in one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub(crate) pid: i32,
    pub(crate) window: Option<Rect>,
}

/// A press goes only onto the app's own window, still where the picture saw it.
pub(crate) fn may_press(hit: Option<Hit>, pid: i32, frame: Rect) -> Result<(), ActError> {
    match hit {
        // The system cannot say what is there.
        None => Err(ActError::Refused),
        Some(hit) if hit.pid != pid => Err(ActError::Changed),
        // In no window, such as an open menu: which window would get the press is unknown.
        Some(Hit { window: None, .. }) => Err(ActError::Refused),
        Some(Hit {
            window: Some(window),
            ..
        }) if window != frame => Err(ActError::Changed),
        Some(_) => Ok(()),
    }
}

pub(crate) fn inside(frame: Rect, at: Point) -> bool {
    let within = |start: i32, length: u32, value: i32| {
        let offset = i64::from(value) - i64::from(start);
        offset >= 0 && offset < i64::from(length)
    };
    within(frame.x_pt, frame.width_pt, at.x_pt) && within(frame.y_pt, frame.height_pt, at.y_pt)
}

/// Where a click's point lies: on the display that holds most of its window, on another one, or on
/// none. Displays and points are global points from the top left of the main display, y down, as
/// accessibility gives bounds; a display's scale plays no part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Home,
    Away,
    Nowhere,
}

/// Displays are compared by their bounds, so mirrored ones count as one.
pub(crate) fn spot(displays: &[Rect], at: Point, window: Rect) -> Spot {
    let Some(&on) = displays.iter().find(|&&display| inside(display, at)) else {
        return Spot::Nowhere;
    };
    let home = displays
        .iter()
        .copied()
        .filter(|&display| overlap(display, window) > 0)
        .max_by_key(|&display| overlap(display, window));
    if home == Some(on) {
        Spot::Home
    } else {
        Spot::Away
    }
}

fn overlap(a: Rect, b: Rect) -> i64 {
    let span = |a_start: i32, a_length: u32, b_start: i32, b_length: u32| {
        let start = i64::from(a_start).max(i64::from(b_start));
        let end = (i64::from(a_start) + i64::from(a_length))
            .min(i64::from(b_start) + i64::from(b_length));
        end.saturating_sub(start).max(0)
    };
    span(a.x_pt, a.width_pt, b.x_pt, b.width_pt).saturating_mul(span(
        a.y_pt,
        a.height_pt,
        b.y_pt,
        b.height_pt,
    ))
}

/// The point as the hit test takes it. Exact for every point a screen can have.
pub(crate) fn hit_point(at: Point) -> Option<(f32, f32)> {
    let exact = |value: i32| i16::try_from(value).ok().map(f32::from);
    Some((exact(at.x_pt)?, exact(at.y_pt)?))
}

/// Where to put the pointer back after a press at `pressed`: where it was, unless it has moved
/// since, which means the person has it.
pub(crate) fn back(was: (f64, f64), now: (f64, f64), pressed: (f64, f64)) -> Option<(f64, f64)> {
    let apart = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    (apart(now, pressed) <= STILL_PT && apart(was, pressed) > STILL_PT).then_some(was)
}

#[cfg(test)]
mod tests {
    use dove_agent::ports::ActError;
    use dove_contract::value::{Point, Rect};

    use std::time::Duration;

    use crate::pointer::rules::{
        Hit, PERSON_HOLDS, Spot, back, hit_point, inside, may_press, person_acting, spot,
    };

    #[test]
    fn the_pointer_stays_the_persons_a_moment_after_they_used_it() {
        let ago = Duration::from_millis;
        assert!(person_acting(ago(200), None));
        assert!(person_acting(ago(200), Some(ago(900))));
        assert!(!person_acting(PERSON_HOLDS, None));
        assert!(!person_acting(ago(3000), Some(ago(10))));
    }

    #[test]
    fn our_own_events_are_not_the_person_acting() {
        let ago = Duration::from_millis;
        assert!(!person_acting(ago(200), Some(ago(250))));
        assert!(!person_acting(ago(200), Some(ago(20))));
    }

    const FRAME: Rect = Rect {
        x_pt: 10,
        y_pt: 40,
        width_pt: 800,
        height_pt: 600,
    };
    const APP: i32 = 501;

    fn hit(pid: i32, window: Option<Rect>) -> Hit {
        Hit { pid, window }
    }

    #[test]
    fn the_apps_own_window_where_the_picture_saw_it_may_be_pressed() {
        assert_eq!(may_press(Some(hit(APP, Some(FRAME))), APP, FRAME), Ok(()));
    }

    #[test]
    fn nothing_known_at_the_point_is_never_pressed() {
        assert_eq!(may_press(None, APP, FRAME), Err(ActError::Refused));
    }

    #[test]
    fn another_process_over_the_point_is_a_changed_screen() {
        assert_eq!(
            may_press(Some(hit(77, Some(FRAME))), APP, FRAME),
            Err(ActError::Changed)
        );
    }

    #[test]
    fn a_part_outside_any_window_such_as_a_menu_is_never_pressed() {
        assert_eq!(
            may_press(Some(hit(APP, None)), APP, FRAME),
            Err(ActError::Refused)
        );
    }

    #[test]
    fn another_window_of_the_app_or_a_moved_one_is_a_changed_screen() {
        let other = Rect { x_pt: 11, ..FRAME };
        assert_eq!(
            may_press(Some(hit(APP, Some(other))), APP, FRAME),
            Err(ActError::Changed)
        );
    }

    #[test]
    fn inside_counts_the_near_edges_and_not_the_far_ones() {
        assert!(inside(FRAME, Point { x_pt: 10, y_pt: 40 }));
        assert!(inside(
            FRAME,
            Point {
                x_pt: 809,
                y_pt: 639
            }
        ));
        assert!(!inside(
            FRAME,
            Point {
                x_pt: 810,
                y_pt: 100
            }
        ));
        assert!(!inside(
            FRAME,
            Point {
                x_pt: 100,
                y_pt: 39
            }
        ));
    }

    #[test]
    fn screen_points_reach_the_hit_test_exactly_and_absurd_ones_not_at_all() {
        assert_eq!(
            hit_point(Point {
                x_pt: -1440,
                y_pt: 900
            }),
            Some((-1440.0, 900.0))
        );
        assert_eq!(
            hit_point(Point {
                x_pt: 40_000,
                y_pt: 0
            }),
            None
        );
    }

    #[test]
    fn the_pointer_goes_back_only_when_nobody_moved_it() {
        let (was, pressed) = ((5.0, 5.0), (300.0, 200.0));
        assert_eq!(back(was, pressed, pressed), Some(was));
        assert_eq!(back(was, (300.4, 200.0), pressed), Some(was));
        assert_eq!(back(was, (340.0, 260.0), pressed), None);
        assert_eq!(back(pressed, pressed, pressed), None);
    }

    const fn rect(x_pt: i32, y_pt: i32, width_pt: u32, height_pt: u32) -> Rect {
        Rect {
            x_pt,
            y_pt,
            width_pt,
            height_pt,
        }
    }

    const MAIN: Rect = rect(0, 0, 1800, 1169);

    #[test]
    fn a_display_left_of_the_main_one_and_reaching_below_it_holds_its_own_clicks() {
        let left = rect(-3008, 0, 3008, 1692);
        let window = rect(-2800, 300, 1600, 1300);
        let displays = [MAIN, left];
        let below_main = Point {
            x_pt: -2000,
            y_pt: 1400,
        };
        assert_eq!(spot(&displays, below_main, window), Spot::Home);
        let on_main = Point {
            x_pt: 900,
            y_pt: 600,
        };
        assert_eq!(spot(&displays, on_main, window), Spot::Away);
        let past_left = Point {
            x_pt: -3009,
            y_pt: 600,
        };
        assert_eq!(spot(&displays, past_left, window), Spot::Nowhere);
    }

    #[test]
    fn a_display_above_the_main_one_has_negative_heights() {
        let above = rect(-200, -1080, 1920, 1080);
        let window = rect(100, -900, 800, 600);
        let at = Point {
            x_pt: 500,
            y_pt: -500,
        };
        assert_eq!(spot(&[MAIN, above], at, window), Spot::Home);
        let under = Point {
            x_pt: 500,
            y_pt: 500,
        };
        assert_eq!(spot(&[MAIN, above], under, window), Spot::Away);
    }

    #[test]
    fn a_window_across_two_displays_belongs_to_the_one_holding_most_of_it() {
        // A display of scale 1 right of a main one of scale 2: both are in points already.
        let right = rect(1800, 200, 1280, 720);
        let window = rect(1700, 300, 1000, 400);
        let on_right = Point {
            x_pt: 2500,
            y_pt: 600,
        };
        assert_eq!(spot(&[MAIN, right], on_right, window), Spot::Home);
        let edge_of_main = Point {
            x_pt: 1750,
            y_pt: 600,
        };
        assert_eq!(spot(&[MAIN, right], edge_of_main, window), Spot::Away);
        let gap_below_right = Point {
            x_pt: 2500,
            y_pt: 1000,
        };
        assert_eq!(spot(&[MAIN, right], gap_below_right, window), Spot::Nowhere);
    }

    #[test]
    fn mirrored_displays_count_as_one_whichever_is_listed_first() {
        let window = rect(100, 100, 800, 600);
        let at = Point {
            x_pt: 500,
            y_pt: 400,
        };
        assert_eq!(spot(&[MAIN, MAIN], at, window), Spot::Home);
    }
}
