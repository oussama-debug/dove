use std::sync::Arc;

use dove_contract::live::DisplayId;
use dove_eyes::frames::{FrameRing, RING};

use crate::frame;

#[test]
fn the_ring_keeps_only_the_newest_frames() {
    let mut ring = FrameRing::default();
    for number in 1..=10 {
        ring.push(Arc::new(frame(1, number)));
    }
    let kept: Vec<u64> = ring.after(0).map(|frame| frame.number).collect();
    assert_eq!(kept.len(), RING);
    assert_eq!(kept.first(), Some(&3));
    assert_eq!(kept.last(), Some(&10));
    let later: Vec<u64> = ring.after(8).map(|frame| frame.number).collect();
    assert_eq!(later, [9, 10]);
}

#[test]
fn each_display_has_its_own_latest_frame() {
    let mut ring = FrameRing::default();
    ring.push(Arc::new(frame(1, 1)));
    ring.push(Arc::new(frame(2, 2)));
    ring.push(Arc::new(frame(1, 3)));
    assert_eq!(
        ring.latest(DisplayId::new(1)).map(|frame| frame.number),
        Some(3)
    );
    assert_eq!(
        ring.latest(DisplayId::new(2)).map(|frame| frame.number),
        Some(2)
    );
    assert!(ring.latest(DisplayId::new(3)).is_none());
}
