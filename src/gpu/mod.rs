//! The race's 3D on the GPU (F10, page Renderer: "GPU renderer"), in place of the game's
//! software renderer. The original stays: switched off, every list is drawn as before.
//!
//! The game draws its 3D as lists of primitives (0x44f0e9 walks a list, jumping by type
//! through 0x4abe10) handed to two C wrappers (0x438030 in the race, 0x40c720 elsewhere). A
//! list's header: [0] the primitives (a null-terminated array of pointers), [4] the target
//! buffer, [0xc] a colour table, [0x10..0x1c] the clip rectangle (x0, y0, x1, y1, inclusive
//! pixels). The primitives are in screen space (24.8 fixed point) and in drawing order (back
//! to front, sorted by one depth per face: wrong in places). The GPU draws them in the same
//! order with a depth buffer of its own, the depths from the game's projected points
//! (`scene.rs`, `render.rs`).
//!
//! The GPU draws palette indices, as the game does: textures and blend tables are the game's
//! own 64 KB pages (256 x 256 bytes), uploaded as they are (`render.rs`). A blending
//! primitive's colour is table[(source << 8) | destination].
//!
//! The picture is read back into the frame buffer right away: the HUD and whatever else the
//! software draws after the list go on top of it as in the original (blending with what is
//! there). Only the lists of a view's 3D go to the GPU (`WORLD_RETURNS`).
//!
//! `RUSTIGNITION_GPU_CHECK=<dir>` compares both renderers (`check.rs`).

mod blend;
mod check;
pub mod effects;
mod render;
pub use render::{BATCHES, LISTS, TRIS};
mod scene;

use recomp::rt::{Cpu, EAX, ESP, call_original};
use recomp::ver::Us;
use std::cell::RefCell;
use win32::platform::options::Row;
use win32::platform::setting::Setting;
use win32::platform::{arg, mem, window};

static GPU: Setting = Setting::new("GpuRenderer", "GPU", false);

/// The settings menu's row.
pub fn options() -> [Row; 1] {
    [Row::on_off(
        "GPU renderer",
        "The race's 3D drawn by the GPU (off: the game's own software renderer)",
        || GPU.get(),
        |on| GPU.set(on),
    )]
}

/// The list wrappers (cdecl: the list).
pub const LIST_RACE: Us = Us(0x438030);
pub const LIST_OTHER: Us = Us(0x40c720);
/// Where the race's drawing (0x436990) calls the list wrapper for a view's 3D: only those
/// lists go to the GPU. The others (the HUD's markers 0x440840, the HUD 0x43ef30, ...) draw
/// small things over what the software drew before them and stay with the software.
const WORLD_RETURNS: [Us; 2] = [Us(0x437b50), Us(0x437dbf)];
/// The frame buffer's pitch.
const PITCH: Us = Us(0x49ca3c);
/// The race's screen size.
const SCREEN_WIDTH: Us = Us(0x553000);
const SCREEN_HEIGHT: Us = Us(0x563c10);

thread_local! {
    static RENDER: RefCell<Option<render::Renderer>> = const { RefCell::new(None) };
}

pub fn list_race(c: &mut Cpu) {
    list(c, LIST_RACE)
}

pub fn list_other(c: &mut Cpu) {
    list(c, LIST_OTHER)
}

/// A pass of the renderer has projected its points (`pictures::objects_to_view`): kept for the
/// depth of the list's corners.
pub fn points_made() {
    if GPU.get() {
        scene::points_made();
    }
}

/// Points the clipping near the camera made (x, y, z; `clip.rs`): kept like the passes' points.
pub fn points_added(points: &[([i32; 3], u32)]) {
    if GPU.get() && !points.is_empty() {
        scene::points_added(points);
    }
}

fn list(c: &mut Cpu, original: Us) {
    let m = mem();
    let l = arg(c, 0);
    let target = m.rd32(l + 4);
    let from = m.rd32(c.r[ESP]);
    if !GPU.get()
        || target != crate::screen::FRAME_BUFFER
        || !WORLD_RETURNS.iter().any(|r| r.at() == from)
        || !window::gl_here()
    {
        crate::hud::list(l);
        call_original(c, original.at());
        return;
    }
    let (w, h) = (m.rd32(SCREEN_WIDTH.at()), m.rd32(SCREEN_HEIGHT.at()));
    let clip = [0x10, 0x14, 0x18, 0x1c].map(|o| m.rd32(l + o) as i32);
    let scene = scene::Scene::read(m.rd32(l), clip, m.rd32(l + 0xc));
    let pitch = m.rd32(PITCH.at());
    if let Some(dir) = check::dir() {
        // the software draws, the GPU into a copy: compared
        call_original(c, original.at());
        let sw = m.slice(target, (pitch * h) as usize);
        let mut gpu = sw.to_vec();
        if draw(&scene, w, h, &mut gpu, pitch, false) {
            check::compare(dir, sw, &gpu, pitch, w, h, &scene);
        }
        return;
    }
    let frame = m.slice(target, (pitch * h) as usize);
    if !draw(&scene, w, h, frame, pitch, effects::any()) {
        call_original(c, original.at());
        return;
    }
    c.r[EAX] = 0;
    // cdecl: only the return address
    c.r[ESP] += 4;
}

/// `scene` drawn by the GPU into `frame` (w x h, rows `pitch` apart); `effects`: in colours
/// too (`effects.rs`).
fn draw(scene: &scene::Scene, w: u32, h: u32, frame: &mut [u8], pitch: u32, effects: bool) -> bool {
    window::with_gl(|gl| {
        RENDER.with_borrow_mut(|r| {
            r.get_or_insert_with(|| render::Renderer::new(gl))
                .draw(gl, scene, w, h, frame, pitch, effects)
        })
    }) == Some(true)
}
