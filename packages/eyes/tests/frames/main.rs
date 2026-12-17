//! One test binary for the frames, a file for each of their parts.

mod port;
mod ring;

use std::time::Instant;

use dove_contract::live::{DisplayId, Frame};
use dove_contract::value::Rect;

fn frame(display: u32, number: u64) -> Frame {
    Frame {
        display: DisplayId::new(display),
        number,
        taken: Instant::now(),
        area: Rect {
            x_pt: 0,
            y_pt: 0,
            width_pt: 1512,
            height_pt: 982,
        },
        width_px: 1512,
        height_px: 982,
        jpeg: Box::new([0xff, 0xd8]),
    }
}
