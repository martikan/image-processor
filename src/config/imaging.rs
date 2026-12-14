use std::path::PathBuf;

use laravel::config::Section;
use laravel::time::ExactDuration;

#[derive(Clone, Section)]
pub struct Imaging {
    /// PNG logo placed bottom-right on watermarked presets.
    #[env("IMAGING_WATERMARK_PATH", default = "resources/watermark/logo.png")]
    pub watermark_path: PathBuf,

    /// Larger images are rejected before full decode.
    #[env("IMAGING_MAX_MEGAPIXELS", default = 40)]
    pub max_megapixels: u32,

    #[env("IMAGING_MAX_KILOBYTES", default = 16384)]
    pub max_kilobytes: u32,

    #[env("IMAGING_WEBP_QUALITY", default = 80.0)]
    pub webp_quality: f32,

    /// Lifetime of presigned output URLs.
    #[env("IMAGING_URL_TTL", minutes, default = 15)]
    pub url_ttl: ExactDuration,
}
