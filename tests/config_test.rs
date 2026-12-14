use std::time::Duration;

use app::config::imaging::Imaging;
use app::imaging::PRESETS;
use laravel::testing::prelude::*;

#[laravel::test]
fn presets_are_thumb_medium_large() {
    let presets: Vec<_> = PRESETS.iter().map(|p| (p.name, p.max_edge, p.watermark)).collect();
    assert_eq!(
        presets,
        [("thumb", 150, false), ("medium", 800, true), ("large", 1600, true)]
    );
}

#[laravel::test]
fn imaging_config_defaults(_app: Application) {
    let config = laravel::config();
    let imaging = config.section::<Imaging>();
    assert_eq!(imaging.watermark_path.to_str(), Some("resources/watermark/logo.png"));
    assert_eq!(imaging.max_megapixels, 40);
    assert_eq!(imaging.max_kilobytes, 16384);
    assert_eq!(imaging.webp_quality, 80.0);
    assert_eq!(Duration::from(imaging.url_ttl), Duration::from_secs(15 * 60));
}
