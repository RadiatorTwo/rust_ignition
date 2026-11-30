//! Widescreen (Hor+, recomp_kit GUIDE 8c): in 800x600 a race takes the window's aspect, 600
//! rows and as many columns as that needs (at most 1400, the renderer's own limit: 0x44f070
//! refuses wider). Menus and loading screens stay as they are.
//!
//! The software renderer is general already: it addresses rows through a table made from the
//! width (0x44f070), the race's views are placed by the screen's width [0x553000] and height
//! [0x563c10] (0x43e2a0), and the cameras' focal lengths in pixels (+0x58 x, +0x5c y; 550 at
//! 800x600) stay: the same height shows the same, the sides show more.
//!
//! Only the frame buffer is too small: a static 0x77240 bytes (800x610). It is moved into memory
//! of the port's own (`FRAME_BUFFER`, `moved`), with room for 1400x600 and a margin around it:
//! the textured perspective triangles that write the row above the buffer (the original's
//! crash with perspective correction on) now write into the margin.
//!
//! The race's screen setup (0x43dea0) sets the display mode (0x456be0, from [0x4ba6e0]) and the
//! frame buffer's screen (0x456cc0: buffer, width, pitch, height, bits) from constants for each
//! resolution; while it runs, both get the wide width.
//!
//! On by default; the settings menu (F10, page Display) switches it (from the next race).

use recomp::rt::{Cpu, call_original};
use recomp::ver::Us;
use std::sync::atomic::{AtomicU32, Ordering};
use win32::platform::mem;
use win32::platform::setting::Setting;

static WIDE: Setting = Setting::new("Widescreen", "WIDE", true);

/// The settings menu's row.
pub fn option() -> win32::platform::options::Row {
    win32::platform::options::Row::on_off(
        "Widescreen",
        "Races as wide as the window (in 800x600), from the next race on",
        || WIDE.get(),
        |on| WIDE.set(on),
    )
}

/// The game's frame buffer (static, 800x610) and where it is moved to. The game also addresses
/// it one byte early ([i + 0x563daf] for i from 1), so the range moved starts there.
const OLD_BUFFER: u32 = 0x563db0;
const OLD_END: u32 = OLD_BUFFER + 0x77240;
/// The port's memory for it, below the guest heap (0x1000000): a margin of 4 KB before the
/// buffer (more than two rows of 1400) and plenty after it.
const REGION: (u32, u32) = (0x00c0_0000, 0x00e0_0000);
pub const FRAME_BUFFER: u32 = REGION.0 + 0x1000;

/// The widest the renderer draws (0x44f070) and the only height that gets wide.
const MAX_WIDTH: u32 = 1400;
const HEIGHT: u32 = 600;
const WIDTH_4_3: u32 = 800;

/// `Game::moved_data`: the frame buffer's addresses (from one byte early) to `FRAME_BUFFER`.
pub fn moved() -> (u32, u32, u32) {
    (Us(OLD_BUFFER - 1).at(), Us(OLD_END).at(), FRAME_BUFFER - 1)
}

/// `Game::on_start`: the moved frame buffer's memory.
pub fn on_start() {
    mem().map(REGION.0, REGION.1);
}

/// The race's screen setup (cdecl, no arguments).
pub const RACE_SCREEN: Us = Us(0x43dea0);
/// The display mode set from [0x4ba6e0] (width), [0x4ba6e4] (height).
pub const SET_MODE: Us = Us(0x456be0);
/// The frame buffer's screen (cdecl: buffer, width, pitch, height, bits).
pub const SCREEN: Us = Us(0x456cc0);
const MODE_WIDTH: Us = Us(0x4ba6e0);
const MODE_HEIGHT: Us = Us(0x4ba6e4);
const SCREEN_WIDTH: Us = Us(0x553000);
const SCREEN_HEIGHT: Us = Us(0x563c10);

/// The wide width while the race's screen setup runs with widescreen on, else 0.
static SETUP: AtomicU32 = AtomicU32::new(0);

/// The wide width for the window's aspect: a multiple of 8, from 800 (4:3 or narrower) to 1400.
fn width() -> u32 {
    let (w, h) = win32::platform::window::window_size();
    let wide = (HEIGHT as u64 * w as u64 / h.max(1) as u64) as u32 & !7;
    wide.clamp(WIDTH_4_3, MAX_WIDTH)
}

pub fn race_screen(c: &mut Cpu) {
    SETUP.store(if WIDE.get() { width() } else { 0 }, Ordering::Relaxed);
    call_original(c, RACE_SCREEN.at());
    SETUP.store(0, Ordering::Relaxed);
}

/// The wide width when `width` x `height` is the 800x600 the race's screen setup gives wide.
fn widens(width: u32, height: u32) -> Option<u32> {
    let wide = SETUP.load(Ordering::Relaxed);
    (wide > 0 && width == WIDTH_4_3 && height == HEIGHT).then_some(wide)
}

pub fn set_mode(c: &mut Cpu) {
    let m = mem();
    let (w, h) = (MODE_WIDTH.at(), MODE_HEIGHT.at());
    if let Some(wide) = widens(m.rd32(w), m.rd32(h)) {
        m.wr32(w, wide);
    }
    call_original(c, SET_MODE.at());
}

pub fn screen(c: &mut Cpu) {
    let m = mem();
    let (w, h) = (SCREEN_WIDTH.at(), SCREEN_HEIGHT.at());
    if let Some(wide) = widens(m.rd32(w), m.rd32(h)) {
        m.wr32(w, wide);
        // the arguments: width and pitch
        let esp = c.r[recomp::rt::ESP];
        m.wr32(esp + 8, wide);
        m.wr32(esp + 12, wide);
    }
    call_original(c, SCREEN.at());
}
