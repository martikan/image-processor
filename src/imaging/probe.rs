use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

use super::ImagingError;

fn detect(bytes: &[u8]) -> Result<(InputFormat, ImageFormat), ImagingError> {
    match image::guess_format(bytes) {
        Ok(ImageFormat::Jpeg) => Ok((InputFormat::Jpeg, ImageFormat::Jpeg)),
        Ok(ImageFormat::Png) => Ok((InputFormat::Png, ImageFormat::Png)),
        Ok(ImageFormat::WebP) => Ok((InputFormat::WebP, ImageFormat::WebP)),
        _ => Err(ImagingError::Unsupported),
    }
}

fn check_pixels(width: u32, height: u32, max_megapixels: u32) -> Result<(), ImagingError> {
    if u64::from(width) * u64::from(height) > u64::from(max_megapixels) * 1_000_000 {
        return Err(ImagingError::TooManyPixels { width, height });
    }
    Ok(())
}

fn reader(bytes: &[u8], format: ImageFormat) -> ImageReader<Cursor<&[u8]>> {
    ImageReader::with_format(Cursor::new(bytes), format)
}

/// The JPEG decoder silently pads truncated scans with gray, so require the end-of-image
/// marker after the start of scan. Entropy-coded data byte-stuffs 0xFF, so 0xFFD9 can't
/// appear inside it.
fn jpeg_is_complete(bytes: &[u8]) -> bool {
    let find = |marker: [u8; 2]| bytes.windows(2).rposition(|w| w == marker);
    matches!((find([0xFF, 0xDA]), find([0xFF, 0xD9])), (Some(sos), Some(eoi)) if eoi > sos)
}

fn corrupt(e: image::ImageError) -> ImagingError {
    ImagingError::Corrupt(e.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputFormat {
    Jpeg,
    Png,
    WebP,
}

impl InputFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::WebP => "webp",
        }
    }

    pub fn mime(&self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::WebP => "image/webp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub format: InputFormat,
    pub width: u32,
    pub height: u32,
}

/// Detect format from magic bytes and read dimensions from the header only.
pub fn probe(bytes: &[u8], max_megapixels: u32) -> Result<Probe, ImagingError> {
    let (format, image_format) = detect(bytes)?;
    let (width, height) = reader(bytes, image_format).into_dimensions().map_err(corrupt)?;
    check_pixels(width, height, max_megapixels)?;
    Ok(Probe { format, width, height })
}

/// Full decode with EXIF orientation applied. Re-encoding later drops all metadata.
pub fn decode_oriented(bytes: &[u8], max_megapixels: u32) -> Result<DynamicImage, ImagingError> {
    let found = probe(bytes, max_megapixels)?;
    let image_format = detect(bytes)?.1;
    if found.format == InputFormat::Jpeg && !jpeg_is_complete(bytes) {
        return Err(ImagingError::Corrupt("jpeg is truncated".into()));
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(found.width);
    limits.max_image_height = Some(found.height);
    let mut reader = reader(bytes, image_format);
    reader.limits(limits);

    let mut decoder = reader.into_decoder().map_err(corrupt)?;
    let orientation = decoder.orientation().map_err(corrupt)?;
    let mut img = DynamicImage::from_decoder(decoder).map_err(corrupt)?;
    img.apply_orientation(orientation);
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::fixture;

    #[test]
    fn probes_jpeg_dimensions() {
        let p = probe(&fixture("landscape.jpg"), 40).unwrap();
        assert_eq!(
            p,
            Probe {
                format: InputFormat::Jpeg,
                width: 3000,
                height: 2000
            }
        );
    }

    #[test]
    fn probes_png() {
        assert_eq!(probe(&fixture("small.png"), 40).unwrap().format, InputFormat::Png);
    }

    #[test]
    fn rejects_gif() {
        assert!(matches!(
            probe(&fixture("anim.gif"), 40),
            Err(ImagingError::Unsupported)
        ));
    }

    #[test]
    fn rejects_non_image() {
        assert!(matches!(probe(b"hello", 40), Err(ImagingError::Unsupported)));
    }

    #[test]
    fn rejects_over_pixel_limit_from_header() {
        assert!(matches!(
            probe(&fixture("huge-header.png"), 40),
            Err(ImagingError::TooManyPixels {
                width: 8000,
                height: 6000
            })
        ));
    }

    #[test]
    fn applies_exif_orientation() {
        let img = decode_oriented(&fixture("exif6.jpg"), 40).unwrap();
        assert_eq!((img.width(), img.height()), (300, 400));
    }

    #[test]
    fn truncated_jpeg_is_corrupt() {
        assert!(matches!(
            decode_oriented(&fixture("truncated.jpg"), 40),
            Err(ImagingError::Corrupt(_))
        ));
    }
}
