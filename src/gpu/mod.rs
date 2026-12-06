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
//! The picture is not read back (`Picture`): what the race draws over the 3D into the frame
//! buffer goes to the GPU too, the HUD's primitive lists and its pictures and text (0x457370),
//! and the present shows the GPU's picture (`window::set_layer`, `own`). Whatever else writes
//! the frame buffer after the 3D (the race start's iris, the end board, the debug text) first
//! has the picture read back into it (`sync`), and the rest of that frame is drawn as before:
//! each list read back right away, the HUD by the software over it. A write to the frame buffer
//! this missed is logged (the frame buffer's write watch). Only the lists of a view's 3D are
//! the world (`WORLD_RETURNS`).
//!
//! `RUSTIGNITION_GPU_CHECK=<dir>` compares both renderers (`check.rs`).

mod blend;
mod check;
pub mod effects;
mod render;
pub use render::{BATCHES, DRAW_US, LISTS, READ_US, TRIS};
mod scene;

use recomp::rt::{Cpu, EAX, ESP, call_original};
use recomp::ver::Us;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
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
    static PICTURE: RefCell<Picture> = const { RefCell::new(Picture::Idle) };
}

/// The frame being drawn.
enum Picture {
    /// no view's 3D drawn on the GPU yet
    Idle,
    /// the views' 3D drawn (their rectangles), not read back; what goes over them, gathered
    Deferred { rects: Vec<[i32; 4]>, over: Vec<scene::Tri> },
    /// read back (`sync`): the rest drawn as before
    Synced,
}

/// The buffer the game's pictures (0x457370) are drawn into (`screen::screen`: the end board
/// draws into one of its own).
pub static SCREEN_BUFFER: AtomicU32 = AtomicU32::new(0);

/// The frame buffer's bytes (pitch x rows).
fn frame_buffer() -> (u32, u32, u32, u32) {
    let m = mem();
    let (w, h, pitch) = (m.rd32(SCREEN_WIDTH.at()), m.rd32(SCREEN_HEIGHT.at()), m.rd32(PITCH.at()));
    (crate::screen::FRAME_BUFFER, w, h, pitch)
}

/// Whether the HUD and the pictures go to the GPU now (a view's 3D is there, not read back).
fn deferred() -> bool {
    PICTURE.with_borrow(|p| matches!(p, Picture::Deferred { .. }))
}

/// Pages of the frame buffer something wrote while its picture was on the GPU: logged (the
/// writer is missed: its pixels do not show).
fn check_writes(at: &str) {
    let (fb, _, h, pitch) = frame_buffer();
    if let Some(pages) = mem().written(fb, fb + pitch * h).filter(|p| !p.is_empty()) {
        static LOGGED: AtomicU32 = AtomicU32::new(0);
        if LOGGED.fetch_add(1, Ordering::Relaxed) < 20 {
            eprintln!("gpu: {} pages of the frame buffer written by the software before {at}", pages.len());
        }
    }
}

/// The gathered triangles drawn over the picture.
fn draw_over(gl: &glow::Context, r: &mut render::Renderer, over: &mut Vec<scene::Tri>) {
    let (_, w, h, _) = frame_buffer();
    r.draw_over(gl, over, w, h, effects::any());
    over.clear();
}

/// Before something writes the frame buffer that cannot go to the GPU: the picture read back
/// into it; the rest of the frame drawn as before.
pub fn sync() {
    if !deferred() {
        return;
    }
    check_writes("a read back");
    let (fb, _, h, pitch) = frame_buffer();
    let Picture::Deferred { rects, mut over } = PICTURE.replace(Picture::Synced) else {
        return;
    };
    let frame = mem().slice(fb, (pitch * h) as usize);
    window::with_gl(|gl| {
        RENDER.with_borrow_mut(|r| {
            let Some(r) = r.as_mut() else { return };
            draw_over(gl, r, &mut over);
            r.finish(gl, &rects, false);
            for &rect in &rects {
                r.read_back(gl, rect, frame, pitch);
            }
        })
    });
}

/// The frame goes to the screen: `whole`, shown from the frame buffer as a whole (`flip_from`),
/// else copied from it (read back first). The next frame starts.
pub fn frame_done(whole: bool) {
    if !whole {
        sync();
    }
    if let Picture::Deferred { rects, mut over } = PICTURE.replace(Picture::Idle) {
        let m = mem();
        let (fb, w, h, pitch) = frame_buffer();
        if m.rd32(SPLIT.at()) == 1 && m.rd32(SPLIT_OFF.at()) == 0 {
            // the line between the two views (0x437ff9): two columns of colour 0 in the middle
            let x = (w / 2) as f32;
            let mut line = scene::fill([x - 1.0, 0.0, x + 1.0, h as f32], 0);
            let clip = [0.0, 0.0, w as f32 - 1.0, h as f32 - 1.0];
            for v in line.iter_mut().flat_map(|t| t.v.iter_mut()) {
                v.clip = clip;
                v.hud = 1.0;
            }
            over.extend(line);
            // it wrote every page: nothing else can be told
            let _ = m.written(fb, fb + pitch * h);
        } else {
            check_writes("the present");
        }
        window::with_gl(|gl| {
            RENDER.with_borrow_mut(|r| {
                let Some(r) = r.as_mut() else { return };
                draw_over(gl, r, &mut over);
                r.finish(gl, &rects, true);
            })
        });
    } else {
        PICTURE.set(Picture::Idle);
    }
}

/// The game's picture drawing (0x457370, no arguments: the picture [0x50ebfc] = {place (x, y
/// 24.8), record, transform or 0}): through its record's texture (0x4612e0: the texture's
/// record by number, 0x40 bytes: +4 width, +8 height, +0x10 u | v << 8 | page) as the sprite of
/// a primitive list (type 7, the record built at 0x4ba758), in the clip rectangle of 0x457020.
/// On the GPU while the frame is (`deferred`), else the game's own.
pub const PICTURE_DRAW: Us = Us(0x457370);
const PICTURE_ARGS: Us = Us(0x50ebfc);
const TEXTURES: Us = Us(0x52038c);
const TEXTURE_COUNT: Us = Us(0x520388);
const TEXTURE_NONE: Us = Us(0x51fb88);
const SPRITE_RECORD: Us = Us(0x4ba758);
const SPRITE_COMMAND: Us = Us(0x4ba778);
const SPRITE_TABLE: Us = Us(0x63f2d8);
/// The pictures' clip rectangle (0x457020): x0, y0, x1, y1 (x1, y1 past its last pixel).
const SPRITE_CLIP: [Us; 4] = [Us(0x63f2c0), Us(0x63f2b8), Us(0x63f2bc), Us(0x63f2b4)];

/// Two views side by side ([0x55306c] 1 and [0x552f58] 0): the race's drawing ends with a
/// line between them, written into the frame buffer.
const SPLIT: Us = Us(0x55306c);
const SPLIT_OFF: Us = Us(0x552f58);

/// The debug text (0x43ec70, with [0x4949bc]) and the race's end board (0x438a60) write the
/// frame buffer themselves: the picture read back before.
pub const DEBUG_TEXT: Us = Us(0x43ec70);
const DEBUG_ON: Us = Us(0x4949bc);
pub const RESULTS: Us = Us(0x438a60);

pub fn debug_text(c: &mut Cpu) {
    if mem().rd32(DEBUG_ON.at()) != 0 {
        sync();
    }
    call_original(c, DEBUG_TEXT.at());
}

pub fn results(c: &mut Cpu) {
    sync();
    call_original(c, RESULTS.at());
}

pub fn picture_draw(c: &mut Cpu) {
    if !deferred() || SCREEN_BUFFER.load(Ordering::Relaxed) != crate::screen::FRAME_BUFFER {
        return call_original(c, PICTURE_DRAW.at());
    }
    let m = mem();
    let args = m.rd32(PICTURE_ARGS.at());
    let (place, rec, transform) = (m.rd32(args), m.rd32(args + 4), m.rd32(args + 8));
    // the texture's record (0x4612e0)
    let id = m.rd32(rec) as i32;
    let tex = if id > 0 && id < m.rd32(TEXTURE_COUNT.at()) as i32 {
        let t = m.rd32(m.rd32(TEXTURES.at()) + 4 * id as u32);
        if t != 0 { t } else { TEXTURE_NONE.at() }
    } else {
        TEXTURE_NONE.at()
    };
    let (tw, th, uvp) = (m.rd32(tex + 4), m.rd32(tex + 8), m.rd32(tex + 0x10));
    // the sprite's record as the game builds it
    let r = SPRITE_RECORD.at();
    let (u0, v0) = ((uvp & 0xff) << 8, uvp & 0xff00);
    let words = [
        m.rd32(rec + 4),
        m.rd32(rec + 8),
        u0,
        v0,
        u0.wrapping_add(tw << 8),
        v0.wrapping_add(th << 8),
        uvp & 0xffff_0000,
        m.rd32(SPRITE_TABLE.at()),
    ];
    for (k, w) in words.into_iter().enumerate() {
        m.wr32(r + 4 * k as u32, w);
    }
    let cmd = SPRITE_COMMAND.at();
    m.wr32(cmd + 4, place);
    m.wr32(cmd + 0xc, transform);
    let matrix = if transform != 0 {
        [0, 1, 2, 3].map(|k| m.rd32(transform + 4 * k))
    } else {
        [0x10000, 0, 0, 0x10000]
    };
    let mut two = scene::sprite(r, matrix, m.rd32(place), m.rd32(place + 4));
    let [x0, y0, x1, y1] = SPRITE_CLIP.map(|a| m.rd32(a.at()) as i32);
    let clip = [x0 as f32, y0 as f32, (x1 - 1) as f32, (y1 - 1) as f32];
    for v in two.iter_mut().flat_map(|t| t.v.iter_mut()) {
        v.clip = clip;
        v.hud = 1.0;
    }
    PICTURE.with_borrow_mut(|p| {
        if let Picture::Deferred { over, .. } = p {
            over.extend(two);
        }
    });
    c.r[ESP] += 4;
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
    let world = WORLD_RETURNS.iter().any(|r| r.at() == from);
    if !GPU.get() || target != crate::screen::FRAME_BUFFER || !window::gl_here() {
        crate::hud::list(l);
        call_original(c, original.at());
        return;
    }
    let clip = || [0x10, 0x14, 0x18, 0x1c].map(|o| m.rd32(l + o) as i32);
    if !world {
        crate::hud::list(l);
        if !deferred() {
            call_original(c, original.at());
            return;
        }
        // over the picture on the GPU
        let scene = scene::Scene::read_flat(m.rd32(l), clip(), m.rd32(l + 0xc));
        PICTURE.with_borrow_mut(|p| {
            if let Picture::Deferred { over, .. } = p {
                over.extend(scene.tris);
            }
        });
        c.r[EAX] = 0;
        c.r[ESP] += 4;
        return;
    }
    let (_, w, h, pitch) = frame_buffer();
    let scene = scene::Scene::read(m.rd32(l), clip(), m.rd32(l + 0xc));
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
    let drawn = if PICTURE.with_borrow(|p| matches!(p, Picture::Synced)) {
        // read back right away, as before
        let frame = m.slice(target, (pitch * h) as usize);
        draw(&scene, w, h, frame, pitch, effects::any())
    } else {
        let effects = effects::any();
        window::with_gl(|gl| {
            RENDER.with_borrow_mut(|r| {
                let r = r.get_or_insert_with(|| render::Renderer::new(gl));
                PICTURE.with_borrow_mut(|p| {
                    if let Picture::Deferred { over, .. } = p {
                        // what went over the view before (the first player's HUD) first
                        draw_over(gl, r, over);
                    }
                });
                r.draw_world(gl, &scene, w, h, effects)
            })
        })
        .flatten()
        .map(|rect| {
            PICTURE.with_borrow_mut(|p| match p {
                Picture::Deferred { rects, .. } => rects.push(rect),
                _ => {
                    // from here on the frame buffer's writes are watched
                    let _ = m.written(target, target + pitch * h);
                    *p = Picture::Deferred { rects: vec![rect], over: Vec::new() };
                }
            })
        })
        .is_some()
    };
    if !drawn {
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
