/// One output size. `max_edge` is the longest side in pixels; images are never upscaled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub max_edge: u32,
    pub watermark: bool,
}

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
