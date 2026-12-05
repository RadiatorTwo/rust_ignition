//! Effects of the GPU renderer (F10, page Effects; only with the GPU renderer on): multisample
//! anti-aliasing and texture filtering. Both need colours, not palette indices: with either on,
//! each batch is also drawn into a picture of colours (`render.rs`), shown where the HUD left
//! the 3D as it was (`window::set_layer`).

use std::sync::atomic::{AtomicU32, Ordering};
use win32::platform::advapi32;
use win32::platform::options::Row;

/// Samples per pixel (0: off).
pub const MSAA_CHOICES: &[u32] = &[0, 2, 4, 8];
/// 0 the original (nearest texel), 1 trilinear, n > 1 anisotropic n x (trilinear too).
pub const FILTER_CHOICES: &[u32] = &[0, 1, 2, 4, 8, 16];

/// A choice saved as a REG_DWORD in the game's key; off (0) by default.
struct Choice {
    /// u32::MAX: not read yet
    value: AtomicU32,
    name: &'static str,
    choices: &'static [u32],
}

impl Choice {
    fn get(&self) -> u32 {
        let v = self.value.load(Ordering::Relaxed);
        if v != u32::MAX {
            return v;
        }
        let v = advapi32::value("", self.name)
            .and_then(|(_, d)| Some(u32::from_le_bytes(d.get(..4)?.try_into().ok()?)))
            .filter(|v| self.choices.contains(v))
            .unwrap_or(0);
        self.value.store(v, Ordering::Relaxed);
        v
    }

    fn set(&self, v: u32) {
        self.value.store(v, Ordering::Relaxed);
        advapi32::set_value("", self.name, 4, &v.to_le_bytes());
    }
}

static MSAA: Choice = Choice {
    value: AtomicU32::new(u32::MAX),
    name: "GpuMsaa",
    choices: MSAA_CHOICES,
};
static FILTER: Choice = Choice {
    value: AtomicU32::new(u32::MAX),
    name: "GpuTextureFilter",
    choices: FILTER_CHOICES,
};

pub fn msaa() -> u32 {
    MSAA.get()
}

pub fn filter() -> u32 {
    FILTER.get()
}

/// Whether any effect is on (else the 3D is drawn in indices only, as before).
pub fn any() -> bool {
    msaa() > 0 || filter() > 0
}

/// The settings menu's rows.
pub fn options() -> [Row; 2] {
    [
        Row::choice(
            "Anti-aliasing",
            "Smooth edges in the race's 3D (multisampling; GPU renderer only)",
            || {
                let text = |n: u32| if n == 0 { "Off".into() } else { format!("{n}x") };
                let cur = MSAA_CHOICES.iter().position(|&n| n == msaa()).unwrap_or(0);
                (MSAA_CHOICES.iter().map(|&n| text(n)).collect(), cur)
            },
            |k| MSAA.set(MSAA_CHOICES[k]),
        ),
        Row::choice(
            "Textures",
            "Filtering of the race's textures (GPU renderer only)",
            || {
                let text = |n: u32| match n {
                    0 => "Original".to_string(),
                    1 => "Trilinear".into(),
                    n => format!("Anisotropic {n}x"),
                };
                let cur = FILTER_CHOICES.iter().position(|&n| n == filter()).unwrap_or(0);
                (FILTER_CHOICES.iter().map(|&n| text(n)).collect(), cur)
            },
            |k| FILTER.set(FILTER_CHOICES[k]),
        ),
    ]
}
