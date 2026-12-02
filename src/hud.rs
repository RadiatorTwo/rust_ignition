//! The race's HUD at more rows than 600 (`screen.rs`): drawn as large as in the original's
//! 800x600. The HUD places its pictures in pixels from a player's view rectangle and the layout
//! for 800x600 ([0x553770], [0x553780]); at 1440 rows it was less than half as large.
//!
//! While a player's HUD draws (0x43ef30), the game sees that view in a screen of 600 rows (the
//! view's rectangle divided by s = rows / 600), and what it draws is scaled by s into the real
//! frame buffer:
//! - pictures and text (0x456d20; the text 0x456660 draws through it): the place scaled, and a
//!   transform of s (16.16 matrix, the same the game uses to turn pictures) given or scaled;
//! - the clip rectangle for pictures (0x456cf0);
//! - the primitive lists (the gauges' needles and bars, flat triangles) drawn through 0x438030:
//!   their clip rectangle and corners (`list`, from `gpu::list`).
//!
//! Settings menu (F10, page HUD): HUD scaled (on by default).

use recomp::rt::{Cpu, ESP, call_original};
use recomp::ver::Us;
use std::cell::Cell;
use win32::platform::options::Row;
use win32::platform::setting::Setting;
use win32::platform::{arg, mem};

static SCALED: Setting = Setting::new("HudScaled", "HUD", true);

/// The settings menu's rows.
pub fn options() -> [Row; 1] {
    [Row::on_off(
        "HUD scaled",
        "The race's HUD as large as at 600 rows (at more rows)",
        || SCALED.get(),
        |on| SCALED.set(on),
    )]
}

/// A player's HUD (cdecl: player, a flag).
pub const HUD_PLAYER: Us = Us(0x43ef30);
/// A picture (cdecl: the picture's record, its place (+0 x, +4 y, 24.8; +8), a transform or 0
/// (f32 scale, f32 turn in radians)): through [0x50ebbc] (0x4571b0).
pub const SPRITE: Us = Us(0x456d20);
/// The pictures' clip rectangle (cdecl: x0, y0, x1, y1): through [0x50ebb4] (0x457020).
pub const SPRITE_CLIP: Us = Us(0x456cf0);
/// The views (pointer; 0x4c bytes each, the rectangle x0 y0 x1 y1 at +0x2c).
const VIEWS: Us = Us(0x552ffc);
const VIEW_SIZE: u32 = 0x4c;
const VIEW_RECT: u32 = 0x2c;
/// The resolution: 2 is 800x600, the only one with more rows (`screen.rs`).
const RESOLUTION: Us = Us(0x552fc0);
const SCREEN_HEIGHT: Us = Us(0x563c10);
const HEIGHT: u32 = 600;
/// Primitive types with three corners (x, y, z; 24.8) from +4: flat, flat blended.
const FLAT: [u32; 2] = [0xf, 0x13];

/// While a player's HUD draws: the scale and the view's real and virtual rectangles.
#[derive(Clone, Copy)]
struct Active {
    s: f64,
    real: [i32; 4],
    virt: [i32; 4],
}

thread_local! {
    static ACTIVE: Cell<Option<Active>> = const { Cell::new(None) };
    static WARNED: Cell<bool> = const { Cell::new(false) };
}

impl Active {
    /// A virtual coordinate (k: 0 x, 1 y, as in the rectangle) in real pixels: the view's
    /// edges exactly.
    fn real(&self, v: i32, k: usize) -> i32 {
        for e in [k, k + 2] {
            if v == self.virt[e] {
                return self.real[e];
            }
        }
        (v as f64 * self.s).round() as i32
    }

    /// A 24.8 coordinate in real pixels.
    fn fixed(&self, v: i32) -> i32 {
        (v as f64 * self.s).round() as i32
    }
}

/// The HUD's scale: rows / 600, when the race has more rows and the setting is on.
fn scale() -> Option<f64> {
    let m = mem();
    let rows = m.rd32(SCREEN_HEIGHT.at());
    (SCALED.get() && m.rd32(RESOLUTION.at()) == 2 && rows > HEIGHT)
        .then(|| rows as f64 / HEIGHT as f64)
}

pub fn hud_player(c: &mut Cpu) {
    let m = mem();
    let Some(s) = scale() else {
        return call_original(c, HUD_PLAYER.at());
    };
    let rect = m.rd32(VIEWS.at()) + arg(c, 0) * VIEW_SIZE + VIEW_RECT;
    let real: [i32; 4] = std::array::from_fn(|k| m.rd32(rect + 4 * k as u32) as i32);
    let virt = real.map(|v| (v as f64 / s).round() as i32);
    for (k, v) in virt.iter().enumerate() {
        m.wr32(rect + 4 * k as u32, *v as u32);
    }
    ACTIVE.set(Some(Active { s, real, virt }));
    call_original(c, HUD_PLAYER.at());
    ACTIVE.set(None);
    for (k, v) in real.iter().enumerate() {
        m.wr32(rect + 4 * k as u32, *v as u32);
    }
}

/// Guest memory of the port's own for a picture's place and transform.
const PLACE: u32 = crate::screen::SCRATCH;
const TRANSFORM: u32 = PLACE + 0x10;

/// Where the race's drawing (0x436990) draws the screen's rounded corners (the screen's size
/// [0x553000], [0x563c10] in 24.8 for the far edges).
const CORNERS: [Us; 4] = [Us(0x437f04), Us(0x437f33), Us(0x437f61), Us(0x437f8f)];
const SCREEN_WIDTH: Us = Us(0x553000);

pub fn sprite(c: &mut Cpu) {
    let m = mem();
    let esp = c.r[ESP];
    let (place, transform) = (arg(c, 1), arg(c, 2));
    let from = m.rd32(esp);
    let s = match ACTIVE.get() {
        Some(a) => a.s,
        None => match scale() {
            Some(s) if CORNERS.iter().any(|r| r.at() == from) => s,
            _ => return call_original(c, SPRITE.at()),
        },
    };
    m.wr32(PLACE + 8, m.rd32(place + 8));
    let size = [SCREEN_WIDTH, SCREEN_HEIGHT].map(|a| (m.rd32(a.at()) as i32) << 8);
    for (k, o) in [0, 4].into_iter().enumerate() {
        let v = m.rd32(place + o) as i32;
        let v = if let Some(a) = ACTIVE.get() {
            a.fixed(v)
        } else {
            // a corner: from the screen's nearest edge
            let e = if v < size[k] / 2 { 0 } else { size[k] };
            e + ((v - e) as f64 * s).round() as i32
        };
        m.wr32(PLACE + o, v as u32);
    }
    let (scale, turn) = if transform == 0 {
        (1.0, 0.0)
    } else {
        (
            f32::from_bits(m.rd32(transform)),
            f32::from_bits(m.rd32(transform + 4)),
        )
    };
    m.wr32(TRANSFORM, (scale * s as f32).to_bits());
    m.wr32(TRANSFORM + 4, turn.to_bits());
    m.wr32(esp + 8, PLACE);
    m.wr32(esp + 12, TRANSFORM);
    call_original(c, SPRITE.at());
}

pub fn sprite_clip(c: &mut Cpu) {
    if let Some(a) = ACTIVE.get() {
        let m = mem();
        let esp = c.r[ESP];
        for k in 0..4 {
            let at = esp + 4 + 4 * k as u32;
            m.wr32(at, a.real(m.rd32(at) as i32, k % 2) as u32);
        }
    }
    call_original(c, SPRITE_CLIP.at());
}

/// A primitive list (header: [0] the primitives' pointers, ending with 0; [0x10..0x1c] the clip
/// rectangle x0 y0 x1-1 y1-1) about to be drawn: in real pixels while a HUD draws.
pub fn list(l: u32) {
    let Some(a) = ACTIVE.get() else {
        return;
    };
    let m = mem();
    // the view's rectangle (the HUD's lists clip to it; the needle's and the bars' lists share
    // a header, set once: scaled once)
    for k in 0..4 {
        let v = if k < 2 { a.real[k] } else { a.real[k] - 1 };
        m.wr32(l + 0x10 + 4 * k as u32, v as u32);
    }
    let mut p = m.rd32(l);
    loop {
        let prim = m.rd32(p);
        if prim == 0 {
            break;
        }
        let ty = m.rd32(prim);
        if FLAT.contains(&ty) {
            for corner in 0..3 {
                for o in [4, 8] {
                    let at = prim + 12 * corner + o;
                    m.wr32(at, a.fixed(m.rd32(at) as i32) as u32);
                }
            }
        } else if !WARNED.replace(true) {
            eprintln!("HUD: primitive type {ty:#x} not scaled");
        }
        p += 4;
    }
}
