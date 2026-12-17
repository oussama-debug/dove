use std::time::{Duration, Instant};

use dove_agent::ports::{
    Picture, PictureFormat, PictureNeed, Place, PlaceError, Shot, ShotWindow, Text, Thousandths,
    picture_due,
};
use dove_contract::value::{Point, Rect};

const FRAME: Rect = Rect {
    x_pt: 100,
    y_pt: 50,
    width_pt: 800,
    height_pt: 600,
};

fn shot() -> Shot {
    Shot {
        picture: Picture {
            number: 3,
            format: PictureFormat::Jpeg,
            bytes: vec![0xFF, 0xD8, 0x42, 0x42],
        },
        width_px: 400,
        height_px: 300,
        window: ShotWindow::new(7),
        frame: FRAME,
    }
}

fn place(x: u16, y: u16) -> Place {
    Place {
        picture: 3,
        x: Thousandths::new(x).unwrap_or_else(|| panic!("{x} is past 1000")),
        y: Thousandths::new(y).unwrap_or_else(|| panic!("{y} is past 1000")),
        what: Text::new("the blue button".to_owned()),
    }
}

#[test]
fn a_place_in_thousandths_lands_on_the_window_in_points() {
    let shot = shot();
    assert_eq!(
        shot.point(&place(0, 0), FRAME),
        Ok(Point {
            x_pt: 100,
            y_pt: 50
        })
    );
    assert_eq!(
        shot.point(&place(500, 500), FRAME),
        Ok(Point {
            x_pt: 500,
            y_pt: 350
        })
    );
    assert_eq!(
        shot.point(&place(999, 999), FRAME),
        Ok(Point {
            x_pt: 899,
            y_pt: 649
        })
    );
}

#[test]
fn a_window_left_of_or_above_the_main_display_keeps_its_sign() {
    let left = Rect {
        x_pt: -1440,
        y_pt: -900,
        ..FRAME
    };
    let shot = Shot {
        frame: left,
        ..shot()
    };
    assert_eq!(
        shot.point(&place(250, 100), left),
        Ok(Point {
            x_pt: -1240,
            y_pt: -840
        })
    );
}

#[test]
fn the_far_edge_is_the_last_point_inside_the_window() {
    assert_eq!(
        shot().point(&place(1000, 1000), FRAME),
        Ok(Point {
            x_pt: 899,
            y_pt: 649
        })
    );
}

#[test]
fn a_place_in_another_picture_is_refused() {
    let other = Place {
        picture: 2,
        ..place(10, 10)
    };
    assert_eq!(shot().point(&other, FRAME), Err(PlaceError::OtherPicture));
}

#[test]
fn an_empty_window_has_no_point() {
    let empty = Rect {
        width_pt: 0,
        ..FRAME
    };
    let shot = Shot {
        frame: empty,
        ..shot()
    };
    assert_eq!(shot.point(&place(0, 0), empty), Err(PlaceError::Outside));
}

#[test]
fn a_moved_or_resized_window_makes_the_picture_stale() {
    let shot = shot();
    let moved = Rect { x_pt: 101, ..FRAME };
    let taller = Rect {
        height_pt: 601,
        ..FRAME
    };
    assert_eq!(shot.point(&place(10, 10), moved), Err(PlaceError::Moved));
    assert_eq!(shot.point(&place(10, 10), taller), Err(PlaceError::Moved));
}

#[test]
fn a_shot_never_prints_what_it_shows() {
    let printed = format!("{:?}", shot());
    assert!(!printed.contains("66"), "{printed}");
    assert!(!printed.contains("255"), "{printed}");
    assert!(printed.contains("4 bytes"), "{printed}");
}

const EVERY: Duration = Duration::from_secs(1);

fn need(elements_readable: bool, asked: bool, changed: bool) -> PictureNeed {
    PictureNeed {
        elements_readable,
        asked,
        changed,
    }
}

#[test]
fn the_first_picture_goes_when_the_elements_cannot_be_read() {
    let now = Instant::now();
    assert!(picture_due(need(false, false, false), None, EVERY, now));
}

#[test]
fn readable_elements_need_no_picture_unless_one_is_asked_for() {
    let now = Instant::now();
    assert!(!picture_due(need(true, false, true), None, EVERY, now));
    assert!(picture_due(need(true, true, true), None, EVERY, now));
}

#[test]
fn no_picture_when_nothing_changed_since_the_last_one() {
    let last = Instant::now();
    let later = last + Duration::from_secs(5);
    assert!(!picture_due(
        need(false, true, false),
        Some(last),
        EVERY,
        later
    ));
    assert!(picture_due(
        need(false, true, true),
        Some(last),
        EVERY,
        later
    ));
}

#[test]
fn never_more_often_than_the_receiver_takes_them() {
    let last = Instant::now();
    let soon = last + Duration::from_millis(999);
    let after = last + EVERY;
    assert!(!picture_due(
        need(false, true, true),
        Some(last),
        EVERY,
        soon
    ));
    assert!(picture_due(
        need(false, true, true),
        Some(last),
        EVERY,
        after
    ));
}

#[test]
fn a_clock_that_seems_to_go_back_sends_nothing() {
    let last = Instant::now() + Duration::from_secs(10);
    let now = last - Duration::from_secs(1);
    assert!(!picture_due(
        need(false, true, true),
        Some(last),
        EVERY,
        now
    ));
}
