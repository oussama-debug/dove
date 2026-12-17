use dove_desktop::place::{
    BAR_HEIGHT, BAR_WIDTH, Display, Island, Point, Rect, Shape, hit, in_points, overlay_over, place,
};

const fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// A MacBook at the origin, 1512 by 982, menu bar 37 high.
const MACBOOK: Rect = rect(0.0, 0.0, 1512.0, 982.0);
/// A bigger display to its right, menu bar 24 high.
const STUDIO: Rect = rect(1512.0, -200.0, 2560.0, 1440.0);

fn macbook(notch: f64) -> Display {
    Display {
        frame: MACBOOK,
        visible: rect(0.0, 0.0, 1512.0, 945.0),
        notch: Some(notch),
    }
}

fn studio() -> Display {
    Display {
        frame: STUDIO,
        visible: rect(1512.0, -200.0, 2560.0, 1416.0),
        notch: None,
    }
}

const ON_MACBOOK: Point = Point { x: 700.0, y: 400.0 };
const ON_STUDIO: Point = Point {
    x: 2500.0,
    y: 300.0,
};

#[test]
fn the_notch_width_is_read_from_the_display() {
    for width in [220.0, 185.0] {
        let placed = place(&[macbook(width)], ON_MACBOOK, None);
        assert_eq!(placed.map(|p| p.shape), Some(Shape::Notch { width }));
    }
}

#[test]
fn a_display_with_no_notch_uses_the_menu_bar() {
    let placed = place(&[studio()], ON_STUDIO, None);
    assert_eq!(placed.map(|p| p.shape), Some(Shape::MenuBar));
}

#[test]
fn full_screen_with_no_notch_is_its_own_shape_and_the_notch_stays_a_notch() {
    let hidden = Display {
        visible: STUDIO,
        ..studio()
    };
    assert_eq!(
        place(&[hidden], ON_STUDIO, None).map(|p| p.shape),
        Some(Shape::FullScreen)
    );
    let notch_hidden = Display {
        visible: MACBOOK,
        ..macbook(220.0)
    };
    assert_eq!(
        place(&[notch_hidden], ON_MACBOOK, None).map(|p| p.shape),
        Some(Shape::Notch { width: 220.0 })
    );
}

#[test]
fn the_bar_is_centred_at_the_top_edge_of_the_display() {
    let placed = place(&[macbook(220.0), studio()], ON_STUDIO, None);
    let expected = rect(
        1512.0 + (2560.0 - BAR_WIDTH) / 2.0,
        1240.0 - BAR_HEIGHT,
        BAR_WIDTH,
        BAR_HEIGHT,
    );
    assert_eq!(placed.map(|p| p.bar), Some(expected));
}

#[test]
fn the_display_with_the_pointer_wins_at_the_press() {
    let displays = [macbook(220.0), studio()];
    assert_eq!(
        place(&displays, ON_STUDIO, None).map(|p| p.display),
        Some(STUDIO)
    );
    assert_eq!(
        place(&displays, ON_MACBOOK, None).map(|p| p.display),
        Some(MACBOOK)
    );
}

#[test]
fn the_run_keeps_its_display_when_the_pointer_moves() {
    let placed = place(&[macbook(220.0), studio()], ON_STUDIO, Some(MACBOOK));
    assert_eq!(placed.map(|p| (p.display, p.gone)), Some((MACBOOK, false)));
}

#[test]
fn a_display_that_goes_away_is_said_and_the_pointer_display_takes_over() {
    let placed = place(&[studio()], ON_STUDIO, Some(MACBOOK));
    assert_eq!(placed.map(|p| (p.display, p.gone)), Some((STUDIO, true)));
}

#[test]
fn a_pointer_on_no_display_falls_back_to_the_main_one_and_no_display_places_nothing() {
    let nowhere = Point {
        x: -5000.0,
        y: -5000.0,
    };
    assert_eq!(
        place(&[macbook(220.0), studio()], nowhere, None).map(|p| p.display),
        Some(MACBOOK)
    );
    assert_eq!(place(&[], ON_MACBOOK, None), None);
}

#[test]
fn only_the_island_itself_takes_the_pointer_not_its_glow() {
    let bar = rect(468.0, 342.0, BAR_WIDTH, BAR_HEIGHT);
    // 448 by 37 at the top of the page, centred: page x 64..512, y 0..37.
    let island = Island {
        x: 64.0,
        y: 0.0,
        width: 448.0,
        height: 37.0,
    };
    let at = |x: f64, y: f64| hit(bar, island, Point { x, y });
    assert!(at(468.0 + 64.0, 982.0 - 1.0));
    assert!(at(468.0 + 511.0, 982.0 - 36.0));
    assert!(!at(468.0 + 63.0, 982.0 - 10.0), "glow left of the island");
    assert!(!at(468.0 + 300.0, 982.0 - 38.0), "glow under the island");
    assert!(!at(100.0, 500.0), "outside the bar");
}

#[test]
fn each_display_is_given_in_points_at_its_own_scale() {
    assert_eq!(
        in_points((0, 0), (3600, 2338), 2.0),
        rect(0.0, 0.0, 1800.0, 1169.0)
    );
    assert_eq!(
        in_points((1800, 0), (1920, 1080), 1.0),
        rect(1800.0, 0.0, 1920.0, 1080.0)
    );
    assert_eq!(
        in_points((0, -2160), (3840, 2160), 2.0),
        rect(0.0, -1080.0, 1920.0, 1080.0)
    );
}

#[test]
fn the_islands_display_is_found_among_the_overlays_though_their_y_runs_the_other_way() {
    // The bigger display sits 200 below the main one's bottom edge in one space, so 200 + 1440 - 982
    // above its top in the other.
    let overlays = [MACBOOK, rect(1512.0, -258.0, 2560.0, 1440.0)];
    assert_eq!(overlay_over(&overlays, MACBOOK, 982.0), Some(0));
    assert_eq!(overlay_over(&overlays, STUDIO, 982.0), Some(1));
    assert_eq!(
        overlay_over(&overlays, rect(0.0, 0.0, 800.0, 600.0), 982.0),
        None
    );
}
