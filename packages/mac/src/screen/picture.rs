use dove_contract::value::Rect;
use image::ExtendedColorType;
use image::codecs::jpeg::JpegEncoder;

/// Small type stays sharp at this quality; higher mostly adds bytes to send.
const QUALITY: u8 = 80;

/// A window the system lists, in its order, front first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    pub(crate) id: u32,
    pub(crate) pid: i32,
    pub(crate) layer: i32,
    pub(crate) on_screen: bool,
    pub(crate) frame: Rect,
}

/// The app's front window: its first ordinary window on screen. Menus, panels above the windows and
/// windows of other apps are skipped.
pub(crate) fn front(windows: impl IntoIterator<Item = Listed>, pid: i32) -> Option<Listed> {
    windows
        .into_iter()
        .find(|window| window.pid == pid && ordinary(window))
}

/// A window a person works in: on screen, with a size, at the level of app windows, so not a
/// menu, the menu bar or a panel above the windows.
pub(crate) const fn ordinary(window: &Listed) -> bool {
    window.layer == 0 && window.on_screen && window.frame.width_pt > 0 && window.frame.height_pt > 0
}

/// One pixel for each point of the window, shrunk evenly until the longer side is at most `largest_px`.
pub(crate) fn fit(width_pt: u32, height_pt: u32, largest_px: u32) -> Option<(u32, u32)> {
    if width_pt == 0 || height_pt == 0 || largest_px == 0 {
        return None;
    }
    let longer = width_pt.max(height_pt);
    if longer <= largest_px {
        return Some((width_pt, height_pt));
    }
    let shrink = |side: u32| {
        let scaled = u64::from(side) * u64::from(largest_px) / u64::from(longer);
        u32::try_from(scaled).ok().map(|scaled| scaled.max(1))
    };
    Some((shrink(width_pt)?, shrink(height_pt)?))
}

/// RGBA pixels as a JPEG, in memory only. `None` when the pixels do not fill `width` by `height`.
pub(crate) fn jpeg(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    if u64::try_from(rgba.len()).ok()? != u64::from(width) * u64::from(height) * 4 {
        return None;
    }
    let mut rgb = Vec::new();
    drop_alpha(rgba, &mut rgb);
    let mut encoded = Vec::new();
    jpeg_into(&rgb, width, height, QUALITY, &mut encoded)?;
    Some(encoded)
}

/// The red, green and blue of each whole RGBA pixel, written over `rgb` so its memory is reused.
pub(crate) fn drop_alpha(rgba: &[u8], rgb: &mut Vec<u8>) {
    rgb.clear();
    rgb.reserve(rgba.len() / 4 * 3);
    let (pixels, _) = rgba.as_chunks::<4>();
    for &[red, green, blue, _] in pixels {
        rgb.extend_from_slice(&[red, green, blue]);
    }
}

/// RGB pixels as a JPEG written over `encoded`. `None` when the pixels do not fill `width` by
/// `height`.
pub(crate) fn jpeg_into(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
    encoded: &mut Vec<u8>,
) -> Option<()> {
    let whole = u64::from(width) * u64::from(height) * 3;
    if width == 0 || height == 0 || u64::try_from(rgb.len()).ok()? != whole {
        return None;
    }
    encoded.clear();
    JpegEncoder::new_with_quality(&mut *encoded, quality)
        .encode(rgb, width, height, ExtendedColorType::Rgb8)
        .ok()
}

#[cfg(test)]
mod tests {
    use dove_contract::value::Rect;

    use crate::screen::picture::{Listed, drop_alpha, fit, front, jpeg, jpeg_into};

    const FRAME: Rect = Rect {
        x_pt: 0,
        y_pt: 25,
        width_pt: 800,
        height_pt: 600,
    };

    fn listed(id: u32, pid: i32, layer: i32, on_screen: bool) -> Listed {
        Listed {
            id,
            pid,
            layer,
            on_screen,
            frame: FRAME,
        }
    }

    #[test]
    fn the_front_window_is_the_apps_first_ordinary_one_on_screen() {
        let windows = [
            listed(1, 9, 0, true),
            listed(2, 7, 25, true),
            listed(3, 7, 0, false),
            listed(4, 7, 0, true),
            listed(5, 7, 0, true),
        ];
        assert_eq!(front(windows, 7).map(|window| window.id), Some(4));
    }

    #[test]
    fn a_window_with_no_size_is_never_the_front_one() {
        let flat = Listed {
            frame: Rect {
                height_pt: 0,
                ..FRAME
            },
            ..listed(1, 7, 0, true)
        };
        assert_eq!(front([flat], 7), None);
        assert_eq!(front([listed(1, 9, 0, true)], 7), None);
    }

    #[test]
    fn a_large_window_shrinks_evenly_to_the_largest_side() {
        assert_eq!(fit(1440, 900, 1280), Some((1280, 800)));
        assert_eq!(fit(900, 1440, 1280), Some((800, 1280)));
        assert_eq!(fit(3008, 1692, 1280), Some((1280, 720)));
    }

    #[test]
    fn a_small_window_keeps_one_pixel_a_point() {
        assert_eq!(fit(800, 600, 1280), Some((800, 600)));
        assert_eq!(fit(1280, 1, 1280), Some((1280, 1)));
    }

    #[test]
    fn a_thin_window_keeps_at_least_one_pixel() {
        assert_eq!(fit(100_000, 3, 1280), Some((1280, 1)));
    }

    #[test]
    fn nothing_to_fit_gives_no_size() {
        assert_eq!(fit(0, 600, 1280), None);
        assert_eq!(fit(800, 0, 1280), None);
        assert_eq!(fit(800, 600, 0), None);
    }

    #[test]
    fn pixels_become_a_whole_jpeg_in_memory() {
        let (width, height) = (64_u32, 48_u32);
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|index| {
                let x = u8::try_from(index % width).unwrap_or(0);
                [x.wrapping_mul(4), 120, 200, 255]
            })
            .collect();
        let encoded = jpeg(&rgba, width, height).unwrap_or_default();
        assert!(encoded.starts_with(&[0xFF, 0xD8]), "no JPEG start");
        assert!(encoded.ends_with(&[0xFF, 0xD9]), "no JPEG end");
    }

    #[test]
    fn pixels_that_do_not_fill_the_size_are_refused_without_a_panic() {
        assert_eq!(jpeg(&[0; 10], 64, 48), None);
        assert_eq!(jpeg(&[0; 64 * 48 * 4], 0, 48), None);
        assert_eq!(jpeg(&[0; 64 * 48 * 4 + 3], 64, 48), None);
    }

    #[test]
    fn dropping_alpha_keeps_each_pixel_in_order_and_reuses_the_buffer() {
        let mut rgb = vec![9; 64];
        drop_alpha(&[1, 2, 3, 255, 4, 5, 6, 0], &mut rgb);
        assert_eq!(rgb, [1, 2, 3, 4, 5, 6]);
        assert!(rgb.capacity() >= 64, "the old memory is kept");
    }

    #[test]
    fn a_trailing_part_pixel_is_left_out() {
        let mut rgb = Vec::new();
        drop_alpha(&[1, 2, 3, 4, 5, 6], &mut rgb);
        assert_eq!(rgb, [1, 2, 3]);
    }

    #[test]
    fn a_jpeg_is_written_over_the_last_one() {
        let rgb = [128_u8; 16 * 8 * 3];
        let mut encoded = vec![7; 4];
        assert_eq!(jpeg_into(&rgb, 16, 8, 75, &mut encoded), Some(()));
        assert!(encoded.starts_with(&[0xFF, 0xD8]), "no JPEG start");
        assert!(encoded.ends_with(&[0xFF, 0xD9]), "no JPEG end");
        assert_eq!(jpeg_into(&rgb, 16, 9, 75, &mut encoded), None);
    }
}
