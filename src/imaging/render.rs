use image::imageops::{self, FilterType};
use image::{DynamicImage, RgbaImage};

use super::{ImagingError, Preset};

#[derive(Clone, Debug)]
pub struct Rendition {
    pub preset: &'static str,
    pub width: u32,
    pub height: u32,
    pub webp: Vec<u8>,
}

/// Longest edge scaled down to `max_edge`, aspect kept, never larger than the input.
pub fn target_size(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= max_edge {
        return (width, height);
    }
    let scale = |side: u32| ((f64::from(side) * f64::from(max_edge) / f64::from(long)).round() as u32).max(1);
    (scale(width), scale(height))
}

/// Logo at 20% of image width (never above its native size), bottom-right, 2% margin (min 4 px).
pub fn apply_watermark(img: &mut RgbaImage, logo: &RgbaImage) {
    let logo_width = (img.width() / 5).min(logo.width());
    if logo_width == 0 {
        return;
    }
    let logo_height = ((u64::from(logo.height()) * u64::from(logo_width) / u64::from(logo.width())) as u32).max(1);
    let margin = (img.width() / 50).max(4);
    let (Some(x), Some(y)) = (
        img.width().checked_sub(logo_width + margin),
        img.height().checked_sub(logo_height + margin),
    ) else {
        return;
    };
    let scaled = imageops::resize(logo, logo_width, logo_height, FilterType::Lanczos3);
    imageops::overlay(img, &scaled, i64::from(x), i64::from(y));
}

pub fn render(
    img: &DynamicImage,
    presets: &[Preset],
    logo: &RgbaImage,
    quality: f32,
) -> Result<Vec<Rendition>, ImagingError> {
    presets
        .iter()
        .map(|preset| {
            let (width, height) = target_size(img.width(), img.height(), preset.max_edge);
            let mut rgba = if (width, height) == (img.width(), img.height()) {
                img.to_rgba8()
            } else {
                img.resize_exact(width, height, FilterType::Lanczos3).to_rgba8()
            };
            if preset.watermark {
                apply_watermark(&mut rgba, logo);
            }
            let webp = webp::Encoder::from_rgba(&rgba, width, height)
                .encode_simple(false, quality)
                .map_err(|e| ImagingError::Encode(format!("{e:?}")))?
                .to_vec();
            Ok(Rendition {
                preset: preset.name,
                width,
                height,
                webp,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use image::{GenericImageView, Rgba};

    use super::*;
    use crate::imaging::{PRESETS, decode_oriented, fixture};

    fn logo() -> RgbaImage {
        RgbaImage::from_pixel(400, 120, Rgba([255, 255, 255, 255]))
    }

    #[test]
    fn target_sizes() {
        assert_eq!(target_size(3000, 2000, 800), (800, 533));
        assert_eq!(target_size(2000, 3000, 150), (100, 150));
        assert_eq!(target_size(100, 50, 1600), (100, 50));
        assert_eq!(target_size(1, 5000, 150), (1, 150));
    }

    #[test]
    fn small_image_is_never_upscaled() {
        let img = decode_oriented(&fixture("small.png"), 40).unwrap();
        let out = render(&img, &PRESETS, &logo(), 80.0).unwrap();
        assert_eq!(out.len(), 3);
        for r in &out {
            assert_eq!((r.width, r.height), (100, 50), "{}", r.preset);
            assert_eq!(&r.webp[..4], b"RIFF");
            let back = image::load_from_memory(&r.webp).unwrap();
            assert_eq!(back.dimensions(), (100, 50));
            assert!(back.color().has_alpha(), "{} lost alpha", r.preset);
        }
    }

    #[test]
    fn landscape_renders_three_sizes() {
        let img = decode_oriented(&fixture("landscape.jpg"), 40).unwrap();
        let sizes: Vec<_> = render(&img, &PRESETS, &logo(), 80.0)
            .unwrap()
            .iter()
            .map(|r| (r.preset, r.width, r.height))
            .collect();
        assert_eq!(
            sizes,
            [("thumb", 150, 100), ("medium", 800, 533), ("large", 1600, 1067)]
        );
    }

    #[test]
    fn watermark_sits_bottom_right() {
        let mut img = RgbaImage::from_pixel(800, 533, Rgba([0, 0, 0, 255]));
        apply_watermark(&mut img, &logo());

        assert!(img.get_pixel(783, 516)[0] > 200, "logo corner should be white");
        assert_eq!(img.get_pixel(10, 10)[0], 0);
        let changed: Vec<u32> = img
            .enumerate_pixels()
            .filter(|(_, _, p)| p[0] > 0)
            .map(|(x, _, _)| x)
            .collect();
        let width = changed.iter().max().unwrap() - changed.iter().min().unwrap() + 1;
        assert_eq!(width, 160);
    }
}
