use std::sync::PoisonError;

use dove_contract::live::DisplayId;
use dove_eyes::frames::Frames;

use crate::frame;

#[test]
fn frames_are_numbered_in_the_order_given_from_every_display() {
    let Frames { sink, ring, newest } = Frames::default();
    sink.give(frame(2, 0));
    sink.give(frame(1, 0));
    let numbers: Vec<(u32, u64)> = ring
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .after(0)
        .map(|frame| (frame.display.get(), frame.number))
        .collect();
    assert_eq!(numbers, [(2, 1), (1, 2)]);
    let newest = newest.borrow().as_ref().map(|frame| frame.display);
    assert_eq!(newest, Some(DisplayId::new(1)));
}

#[test]
fn a_frame_shows_its_size_and_never_its_pixels() {
    let shown = format!("{:?}", frame(1, 1));
    assert!(shown.contains("jpeg_bytes: 2"));
    assert!(!shown.contains("255"));
}
