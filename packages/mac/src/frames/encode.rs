use screencapturekit::screenshot_manager::{CGImage, CGImageExt};

use crate::screen::picture::{drop_alpha, jpeg_into};

/// Fine detail survives at this quality, and a frame stays small enough to keep several.
const QUALITY: u8 = 75;

/// Turns pictures into JPEGs, keeping its buffers from one picture to the next.
#[derive(Debug, Default)]
pub(crate) struct Encoder {
    rgba: Vec<u8>,
    rgb: Vec<u8>,
    jpeg: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Encoded {
    pub(crate) width_px: u32,
    pub(crate) height_px: u32,
    pub(crate) jpeg: Box<[u8]>,
}

impl Encoder {
    pub(crate) fn encode(&mut self, image: &CGImage) -> Option<Encoded> {
        let width_px = u32::try_from(image.width()).ok()?;
        let height_px = u32::try_from(image.height()).ok()?;
        let whole = image.width().checked_mul(image.height())?.checked_mul(4)?;
        self.rgba.resize(whole, 0);
        image.rgba_data_into(&mut self.rgba).ok()?;
        self.compress(width_px, height_px)
    }

    fn compress(&mut self, width_px: u32, height_px: u32) -> Option<Encoded> {
        drop_alpha(&self.rgba, &mut self.rgb);
        jpeg_into(&self.rgb, width_px, height_px, QUALITY, &mut self.jpeg)?;
        Some(Encoded {
            width_px,
            height_px,
            jpeg: Box::from(self.jpeg.as_slice()),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::frames::encode::Encoder;

    fn filled(width: u32, height: u32) -> Encoder {
        let rgba = (0..width * height)
            .flat_map(|index| {
                let shade = u8::try_from(index % 256).unwrap_or(0);
                [shade, 90, 180, 255]
            })
            .collect();
        Encoder {
            rgba,
            ..Encoder::default()
        }
    }

    #[test]
    fn pixels_become_a_jpeg_of_their_size() {
        let mut encoder = filled(40, 30);
        let encoded = encoder.compress(40, 30);
        assert_eq!(
            encoded.as_ref().map(|e| (e.width_px, e.height_px)),
            Some((40, 30))
        );
        let jpeg = encoded.map(|e| e.jpeg).unwrap_or_default();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]), "no JPEG start");
        assert!(jpeg.ends_with(&[0xFF, 0xD9]), "no JPEG end");
    }

    #[test]
    fn the_next_picture_reuses_the_buffers() {
        let mut encoder = filled(40, 30);
        assert!(encoder.compress(40, 30).is_some());
        let kept = (encoder.rgb.capacity(), encoder.jpeg.capacity());
        assert!(encoder.compress(40, 30).is_some());
        assert_eq!((encoder.rgb.capacity(), encoder.jpeg.capacity()), kept);
    }

    #[test]
    fn pixels_that_do_not_fill_the_size_give_nothing() {
        let mut encoder = filled(40, 30);
        assert_eq!(encoder.compress(40, 31), None);
        assert_eq!(encoder.compress(0, 30), None);
    }
}
