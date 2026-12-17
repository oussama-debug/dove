use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x_pt: i32,
    pub y_pt: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x_pt: i32,
    pub y_pt: i32,
    pub width_pt: u32,
    pub height_pt: u32,
}
