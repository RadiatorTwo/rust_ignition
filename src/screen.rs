//! The race's resolution and widescreen (Hor+, recomp_kit GUIDE 8c/8d). When the game's
//! resolution is 800x600, a race gets the rows chosen in the settings menu (600 as the
//! original, more up to 2160, or the window's height) and as many columns as the window's
//! aspect needs (4:3 with widescreen off). Menus and loading screens stay as they are.
//!
//! The software renderer is general: it addresses rows through a table made from the width
//! (0x44f070), the race's views are placed by the screen's width [0x553000] and height
//! [0x563c10] (0x43e2a0), and the cameras' focal lengths (+0x58 x, +0x5c y, 550 at 800x600) are
//! pixels: a wider screen alone shows more at the sides; more rows need the focal lengths
//! scaled by rows / 600 to show the same.
//!
//! What was made for 800x600 at most, changed before compiling:
//! - the frame buffer, a static 0x77240 bytes (800x610): moved into memory of the port's own
//!   (`moved`), with a margin before it. The textured perspective triangles that write the
//!   row above the buffer (the original's crash with perspective correction on) write there.
//! - the row table (0x49ca44, 600 entries, the reciprocal table right after it): moved too.
//! - 0x44f070 refuses more than 1400x600 and fills 600 rows of the table (`PATCHES`).
//! - the polygon edge buffers (heap: a first row, a count, then 4 and 12 bytes a row) are
//!   allocated for 600 rows (three allocation sites, `PATCHES`).
//!
//! The race's screen setup (0x43dea0) sets the display mode (0x456be0, from [0x4ba6e0]) and the
//! frame buffer's screen (0x456cc0: buffer, width, pitch, height, bits) from constants for each
//! resolution; while it runs, both get the chosen size, and after it the focal lengths.
//!
//! Settings menu (F10, page Display): Widescreen (on by default) and Resolution, from the
//! next race on.

use recomp::rt::{Cpu, ESP, call_original};
use recomp::ver::Us;
use std::sync::atomic::{AtomicU32, Ordering};
use win32::platform::options::Row;
use win32::platform::setting::Setting;
use win32::platform::{advapi32, mem};

static WIDE: Setting = Setting::new("Widescreen", "WIDE", true);

/// The rows a race can have; 0 the window's height.
const ROW_CHOICES: [u32; 7] = [600, 720, 900, 1080, 1440, 2160, 0];
/// The chosen rows (an entry of `ROW_CHOICES`), u32::MAX until read from the registry.
static ROWS: AtomicU32 = AtomicU32::new(u32::MAX);
const ROWS_VALUE: &str = "RaceRows";

fn rows_setting() -> u32 {
    let v = ROWS.load(Ordering::Relaxed);
    if v != u32::MAX {
        return v;
    }
    let v = advapi32::value("", ROWS_VALUE)
        .and_then(|(_, d)| Some(u32::from_le_bytes(d.get(..4)?.try_into().ok()?)))
        .filter(|v| ROW_CHOICES.contains(v))
        .unwrap_or(0);
    ROWS.store(v, Ordering::Relaxed);
    v
}

/// The settings menu's rows.
pub fn options() -> [Row; 2] {
    [
        Row::on_off(
            "Widescreen",
            "Races as wide as the window (in 800x600), from the next race on",
            || WIDE.get(),
            |on| WIDE.set(on),
        ),
        Row::choice(
            "Race resolution",
            "A race's rows (in 800x600; 600 as the original), from the next race on",
            || {
                let names = ROW_CHOICES
                    .iter()
                    .map(|&r| match r {
                        0 => "Window".to_string(),
                        600 => "600 (original)".to_string(),
                        r => r.to_string(),
                    })
                    .collect();
                let now = rows_setting();
                (names, ROW_CHOICES.iter().position(|&r| r == now).unwrap_or(0))
            },
            |k| {
                let v = ROW_CHOICES[k];
                ROWS.store(v, Ordering::Relaxed);
                advapi32::set_value("", ROWS_VALUE, 4, &v.to_le_bytes());
            },
        ),
    ]
}

/// The largest screen: 2160 rows, 21:9 at that.
const MAX_ROWS: u32 = 2160;
const MAX_WIDTH: u32 = 5120;
/// The game's own 800x600.
const WIDTH_4_3: u32 = 800;
const HEIGHT: u32 = 600;

/// The game's frame buffer (static, 800x610) and row table (600 entries). The game also
/// addresses the buffer one byte early ([i + 0x563daf] for i from 1): moved from there.
const OLD_BUFFER: (u32, u32) = (0x563db0 - 1, 0x563db0 + 0x77240);
const OLD_ROWS: (u32, u32) = (0x49ca44, 0x49ca44 + 4 * HEIGHT);
/// The port's memory for them (above the guest heap's arena): the row table, then the frame
/// buffer after a margin wider than the widest row.
const REGION: (u32, u32) = (0x4000_0000, 0x4100_0000);
const ROW_TABLE: u32 = REGION.0;
pub const FRAME_BUFFER: u32 = REGION.0 + 0x1_0000;
const _: () = assert!(ROW_TABLE + 4 * MAX_ROWS + MAX_WIDTH <= FRAME_BUFFER);
/// A page of memory of the port's own (`hud.rs`), at the region's end.
pub const SCRATCH: u32 = REGION.1 - 0x1000;
const _: () = assert!(FRAME_BUFFER + MAX_WIDTH * (MAX_ROWS + 2) <= SCRATCH);

/// `Game::moved_data`.
pub fn moved() -> Vec<(u32, u32, u32)> {
    vec![
        (Us(OLD_BUFFER.0).at(), Us(OLD_BUFFER.1).at(), FRAME_BUFFER - 1),
        (Us(OLD_ROWS.0).at(), Us(OLD_ROWS.1).at(), ROW_TABLE),
    ]
}

/// `Game::code_patches`: the renderer's limits raised to `MAX_WIDTH` x `MAX_ROWS`.
pub fn patches() -> Vec<(u32, &'static [u8], &'static [u8])> {
    // 8 + rows * 4 and 8 + rows * 12 bytes, with room to spare
    const EDGES: [u8; 5] = push(8 + 4 * (MAX_ROWS + 8));
    const SPANS: [u8; 5] = push(8 + 12 * (MAX_ROWS + 8));
    const fn push(v: u32) -> [u8; 5] {
        let b = v.to_le_bytes();
        [0x68, b[0], b[1], b[2], b[3]]
    }
    const fn imm(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }
    const W: [u8; 4] = imm(MAX_WIDTH);
    const H: [u8; 4] = imm(MAX_ROWS);
    let table: [(u32, &'static [u8], &'static [u8]); 9] = [
        // 0x44f070: cmp eax, 1400; cmp ebx, 600; the row table filled for 600 rows
        (0x44f071, &[0x3d, 0x78, 0x05, 0, 0], &[0x3d, W[0], W[1], W[2], W[3]]),
        (0x44f078, &[0x81, 0xfb, 0x58, 0x02, 0, 0], &[0x81, 0xfb, H[0], H[1], H[2], H[3]]),
        (0x44f0cf, &[0x66, 0xb9, 0x58, 0x02], &[0x66, 0xb9, H[0], H[1]]),
        // the edge buffers: push 0x1c28, push 0x968 at three places
        (0x44ff29, &[0x68, 0x28, 0x1c, 0, 0], &SPANS),
        (0x44ff3b, &[0x68, 0x68, 0x09, 0, 0], &EDGES),
        (0x452779, &[0x68, 0x28, 0x1c, 0, 0], &SPANS),
        (0x45278b, &[0x68, 0x68, 0x09, 0, 0], &EDGES),
        (0x452019, &[0x68, 0x28, 0x1c, 0, 0], &SPANS),
        (0x45202b, &[0x68, 0x68, 0x09, 0, 0], &EDGES),
    ];
    table.iter().map(|&(a, old, new)| (Us(a).at(), old, new)).collect()
}

/// `Game::on_start`: the moved row table's and frame buffer's memory.
pub fn on_start() {
    mem().map(REGION.0, REGION.1);
}

/// The race's screen setup (cdecl, no arguments).
pub const RACE_SCREEN: Us = Us(0x43dea0);
/// The display mode set from [0x4ba6e0] (width), [0x4ba6e4] (height).
pub const SET_MODE: Us = Us(0x456be0);
/// The frame buffer's screen (cdecl: buffer, width, pitch, height, bits).
pub const SCREEN: Us = Us(0x456cc0);
const MODE_SIZE: Us = Us(0x4ba6e0);
const SCREEN_WIDTH: Us = Us(0x553000);
const SCREEN_HEIGHT: Us = Us(0x563c10);
/// The cameras (pointer; 0xc8 bytes each, focal lengths x +0x58, y +0x5c) and players.
const CAMERAS: Us = Us(0x5daff4);
const CAMERA_SIZE: u32 = 0xc8;
const FOCAL: [u32; 2] = [0x58, 0x5c];
const PLAYERS: Us = Us(0x6192f0);

/// The size while the race's screen setup runs (w << 16 | h), 0 when it stays 800x600.
static SETUP: AtomicU32 = AtomicU32::new(0);

/// The race's screen for the window and the settings: rows, and columns for the aspect (a
/// multiple of 8).
fn size() -> (u32, u32) {
    let (ww, wh) = win32::platform::window::window_size();
    let rows = match rows_setting() {
        0 => wh.clamp(HEIGHT, MAX_ROWS),
        r => r,
    };
    let (aw, ah) = if WIDE.get() { (ww.max(1), wh.max(1)) } else { (4, 3) };
    let w = (rows as u64 * aw as u64 / ah as u64) as u32 & !7;
    (w.clamp(rows * 4 / 3 & !7, MAX_WIDTH), rows)
}

/// The game's settings read from ign_win.btz (cdecl, no arguments).
pub const LOAD_SETTINGS: Us = Us(0x419260);
/// The game's resolution: 0 320x200, 1 640x480, 2 800x600 (byte 0x10b of ign_win.btz, 0 in a
/// fresh one; numpad + and - change it in a race).
const RESOLUTION: Us = Us(0x552fc0);
/// Always 800x600: only that one gets the port's rows and columns, the others were a blurry
/// picture stretched over the window, whatever the port's settings said.
const RESOLUTION_800: u32 = 2;

pub fn load_settings(c: &mut Cpu) {
    call_original(c, LOAD_SETTINGS.at());
    mem().wr32(RESOLUTION.at(), RESOLUTION_800);
}

pub fn race_screen(c: &mut Cpu) {
    // numpad + and - change the resolution right before the race's screen setup
    mem().wr32(RESOLUTION.at(), RESOLUTION_800);
    let (w, h) = size();
    // in the log: a race that once did not get its size (seen in split screen, not again)
    let (ww, wh) = win32::platform::window::window_size();
    eprintln!("race screen: {w}x{h} (window {ww}x{wh})");
    let changed = (w, h) != (WIDTH_4_3, HEIGHT);
    SETUP.store(if changed { w << 16 | h } else { 0 }, Ordering::Relaxed);
    call_original(c, RACE_SCREEN.at());
    SETUP.store(0, Ordering::Relaxed);
    let m = mem();
    if changed && m.rd32(SCREEN_HEIGHT.at()) == h {
        // the same picture in more rows: focal lengths scaled
        let cams = m.rd32(CAMERAS.at());
        for p in 0..m.rd32(PLAYERS.at()) {
            for f in FOCAL {
                let a = cams + p * CAMERA_SIZE + f;
                m.wr32(a, (m.rd32(a) as u64 * h as u64 / HEIGHT as u64) as u32);
            }
        }
    }
}

/// The chosen size when `w` x `h` is the 800x600 the race's screen setup changes.
fn changes(w: u32, h: u32) -> Option<(u32, u32)> {
    let s = SETUP.load(Ordering::Relaxed);
    (s != 0 && (w, h) == (WIDTH_4_3, HEIGHT)).then_some((s >> 16, s & 0xffff))
}

pub fn set_mode(c: &mut Cpu) {
    let m = mem();
    let a = MODE_SIZE.at();
    if let Some((w, h)) = changes(m.rd32(a), m.rd32(a + 4)) {
        m.wr32(a, w);
        m.wr32(a + 4, h);
    }
    call_original(c, SET_MODE.at());
}

pub fn screen(c: &mut Cpu) {
    let m = mem();
    let (wa, ha) = (SCREEN_WIDTH.at(), SCREEN_HEIGHT.at());
    if let Some((w, h)) = changes(m.rd32(wa), m.rd32(ha)) {
        m.wr32(wa, w);
        m.wr32(ha, h);
        // the arguments: buffer, width, pitch, height
        let esp = c.r[ESP];
        m.wr32(esp + 8, w);
        m.wr32(esp + 12, w);
        m.wr32(esp + 16, h);
    }
    let buffer = win32::platform::arg(c, 0);
    crate::gpu::SCREEN_BUFFER.store(buffer, std::sync::atomic::Ordering::Relaxed);
    call_original(c, SCREEN.at());
}

/// The race start's iris (cdecl: its size, growing): an ellipse around the screen's middle,
/// black outside. Each row is blended (the table [0x5dfe64], (mask << 8) | pixel) with a row of
/// a mask (from [0x553080], 800 wide): mask row r is open r pixels left and right of its
/// middle, and the game takes the row r that is the ellipse's half width in that row. Made for
/// at most 800 columns: wider, the game read the mask beyond its rows' ends and beyond its last
/// row (three ellipses and rows of garbage). Here the same in Rust, the mask's row and column
/// taken at 800 / width: at 800 columns exactly the game's.
pub const IRIS: Us = Us(0x438210);
const IRIS_MASK: Us = Us(0x553080);
const IRIS_TABLE: Us = Us(0x5dfe64);
const MASK_WIDTH: i32 = 800;

pub fn iris(c: &mut Cpu) {
    // it blends the picture: read back from the GPU first
    crate::gpu::sync();
    let m = mem();
    let size = win32::platform::arg(c, 0) as i32;
    let (w, h) = (m.rd32(SCREEN_WIDTH.at()) as i32, m.rd32(SCREEN_HEIGHT.at()) as i32);
    let (mask, table) = (m.rd32(IRIS_MASK.at()), m.rd32(IRIS_TABLE.at()));
    c.r[ESP] += 4;
    if w <= 0 || h <= 0 {
        return;
    }
    // the game's arithmetic: x87 doubles, truncated to integers (__ftol)
    let scale = (w / 320) as f64;
    let radius = (4.0 * size as f64 * scale) as i32;
    let (first, end) = ((-100.0 * scale) as i32, 300.0 * scale);
    let (mid_y, mid_x) = (h / 2, w / 2);
    let k = MASK_WIDTH as f64 / w as f64;
    let mut y = first;
    while (y as f64) < end {
        let half = if mid_y - radius < y && mid_y + radius > y {
            let q = (radius - mid_y + y) as f64 / (2.0 * radius as f64);
            let a = ((q - 0.5) * 2.0).asin();
            (radius as f64 * w as f64 * a.cos() / h as f64 * 0.75) as i32
        } else {
            0
        }
        .max(0);
        if half <= mid_x + 4 && (0..h).contains(&y) {
            let row = FRAME_BUFFER + (y * w) as u32;
            // the mask's row and its middle at 800 / width
            let r = (half as f64 * k) as i32;
            let mrow = m.slice(mask.wrapping_add((r * MASK_WIDTH) as u32), MASK_WIDTH as usize);
            let blend = m.slice(table, 0x1_0000);
            for (x, p) in m.slice(row, w as usize).iter_mut().enumerate() {
                let col = MASK_WIDTH / 2 + ((x as i32 - mid_x) as f64 * k).floor() as i32;
                let v = mrow[col.clamp(0, MASK_WIDTH - 1) as usize] as usize;
                *p = blend[v << 8 | *p as usize];
            }
        }
        y += 1;
    }
}
