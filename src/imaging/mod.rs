//! Framework-free image work: probe, orient, resize, watermark, encode.
//! All functions are CPU-bound; async callers run them in `spawn_blocking`.

mod probe;
mod render;

pub use probe::{InputFormat, Probe, decode_oriented, probe};
pub use render::{Rendition, apply_watermark, render, target_size};

/// One output size. `max_edge` is the longest side in pixels; images are never upscaled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub max_edge: u32,
    pub watermark: bool,
}

/// Hard input limits. Constants, not env: the validation rule and error text use them directly.
pub const MAX_KILOBYTES: u32 = 16 * 1024;
pub const MAX_MEGAPIXELS: u32 = 40;

pub const PRESETS: [Preset; 3] = [
    Preset {
        name: "thumb",
        max_edge: 150,
        watermark: false,
    },
    Preset {
        name: "medium",
        max_edge: 800,
        watermark: true,
    },
    Preset {
        name: "large",
        max_edge: 1600,
        watermark: true,
    },
];

#[derive(Debug, thiserror::Error)]
pub enum ImagingError {
    #[error("unsupported image format")]
    Unsupported,
    #[error("image is {width}x{height}, over the pixel limit")]
    TooManyPixels { width: u32, height: u32 },
    #[error("corrupt image: {0}")]
    Corrupt(String),
    #[error("encode failed: {0}")]
    Encode(String),
}

impl ImagingError {
    /// Message safe to show to API clients and store on the job row.
    pub fn safe_message(&self) -> &'static str {
        match self {
            Self::Unsupported | Self::Corrupt(_) => "unsupported or corrupt image",
            Self::TooManyPixels { .. } => "image exceeds 40 megapixels",
            Self::Encode(_) => "processing failed",
        }
    }

    /// Retrying will not help: the input itself is bad.
    pub fn is_permanent(&self) -> bool {
        !matches!(self, Self::Encode(_))
    }
}

#[cfg(test)]
pub(crate) fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
