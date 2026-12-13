//! The race at a fixed logic rate with pictures in between (recomp_kit GUIDE 8b), and the pace of
//! every picture (F10: VSync, Max FPS).
//!
//! The game's frame (0x4172b0) runs in a busy loop. In a race it asks the time step (0x420c00:
//! ticks of 1/36 s since the last logic step) and runs the logic only once a whole tick has
//! passed: at most 36 logic frames a second, each followed by its one picture. The logic takes
//! the step as its time (`dt`, up to 10.8 ticks), and parts of it take whole ticks out of it.
//! A step shorter than a tick is never given (GUIDE 8b, point 15).
//!
//! Here the race's logic runs on a steady grid of 36 frames a second (`LOGIC`), each one tick
//! long, and while the next is not due the race's drawing runs again as a picture of its own.
//! A logic frame shows the picture drawn last before it draws its own (0x43e6c0 before
//! 0x436990): in the race that present is skipped and each drawing is shown at once.
//!
//! Outside the race (menus, the pause) the game draws a picture each pass of its loop: the flip
//! keeps them to the pace chosen (the original's flip waited for the display's refresh).

use recomp::rt::{Cpu, EAX, ESP, call_original};
use recomp::ver::Us;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use win32::platform::options::Row;
use win32::platform::tween::{self, LogicClock, Pacer, Statics};
use win32::platform::{
    frame_limit, guest_call, hold_turn, input_clock, mem, options, without_turn,
};

/// The time step: ticks since the last logic step (a double in st0); below 1 the step is not
/// taken (the last step's time `LAST_TICKS` stays).
pub const TIME_STEP: Us = Us(0x420c00);
/// Where the race's frame (0x4172b0) goes on after asking the time step for its logic.
const AFTER_RACE_STEP: Us = Us(0x417413);
/// The game's clock in ms (0x412460 reads it) and where the loop keeps it.
pub const GAME_CLOCK: Us = Us(0x412460);
const CLOCK_MS: Us = Us(0x49373c);
/// The game's clock itself: ms it ran (it goes on with the real time while the game runs).
const CLOCK_SUM: Us = Us(0x4937ac);
/// The time of the last logic step, in ticks (double).
const LAST_TICKS: Us = Us(0x603ad0);
/// Ticks a millisecond.
const TICKS_PER_MS: f64 = 0.036;

/// The trains' own pace: after its logic the race's frame adds the ticks since the last frame
/// (from the ms since the race's start) to this and moves the trains (0x4357a0) once for each
/// whole tick in it. When the countdown ends the race's start is set anew and it falls far
/// below zero: the trains wait a few seconds (the original does so too).
const TRAIN_DUE: Us = Us(0x563bd0);

/// The race's state: 4 while it runs (the logic runs only then).
const RACE_STATE: Us = Us(0x552f18);
/// With `MODE` 2 the logic stands still while this is set.
const STILL: Us = Us(0x494990);
const MODE: Us = Us(0x552f10);

/// The present: the frame buffer copied to the back buffer and flipped.
pub const PRESENT: Us = Us(0x43e6c0);
/// The race frame's own present, before its logic's fixed steps and its drawing.
const AFTER_EARLY_PRESENT: Us = Us(0x4177f8);
/// The race's drawing into the frame buffer: 3D, then the HUD (cdecl, the time step as a
/// double).
pub const RACE_DRAW: Us = Us(0x436990);
/// Where the race's frame goes on after its drawing.
const AFTER_RACE_DRAW: Us = Us(0x4179d0);
/// The flip (cdecl, the screen's record): every picture of the game passes here.
pub const FLIP: Us = Us(0x456c90);

/// The logic rate: ticks a second.
const RATE: u32 = 36;

/// The game's static data (.data) put back after each picture. The frame buffer, left as the
/// picture drew it, is no longer in it (`screen::FRAME_BUFFER`).
static STATICS: Statics = Statics {
    range: (0x47c000, 0x64bf80),
    left: &[],
};

/// The heap put back after a picture's drawing (before its present, which writes the
/// DirectDraw surfaces there). The race's drawing writes the player's car record (a counter of
/// its tyre marks' ring, smoothed values) and the tyre marks into two textures.
static HEAP: Mutex<Kept> = Mutex::new(Kept { lo: 0, kept: Vec::new() });

/// The heap's arena (win32's guest heap): from here up as far as blocks are used.
const HEAP_LO: u32 = 0x0100_0000;

/// A copy of guest memory from `lo` up, kept up to date page by page (the guest memory's write
/// watch, as `tween::Statics` does for the static data): `save` copies the pages written since
/// the last picture, `restore` puts back those the picture wrote.
struct Kept {
    lo: u32,
    kept: Vec<u8>,
}

impl Kept {
    /// The heap's end: past its highest used block, whole pages.
    fn hi() -> u32 {
        let top = win32::platform::heap_blocks()
            .into_iter()
            .map(|(a, n)| a + n)
            .max()
            .unwrap_or(HEAP_LO);
        (top.max(HEAP_LO) + 0xfff) & !0xfff
    }

    /// The heap as it is now (the token for `restore`: its end).
    fn save(&mut self) -> u32 {
        let (lo, hi) = (HEAP_LO, Self::hi());
        let m = mem();
        let len = (hi - lo) as usize;
        match m.written(lo, hi) {
            Some(pages) if self.lo == lo && self.kept.len() == len => {
                for p in pages {
                    let at = (p - lo) as usize;
                    self.kept[at..at + 0x1000].copy_from_slice(m.slice(p, 0x1000));
                }
            }
            _ => {
                self.lo = lo;
                self.kept.clear();
                self.kept.extend_from_slice(m.slice(lo, len));
            }
        }
        hi
    }

    /// Put back the pages written since `save`.
    fn restore(&mut self, hi: u32) {
        let m = mem();
        match m.written(self.lo, hi) {
            Some(pages) => {
                for p in pages {
                    let at = (p - self.lo) as usize;
                    m.slice(p, 0x1000).copy_from_slice(&self.kept[at..at + 0x1000]);
                }
                let _ = m.written(self.lo, hi);
            }
            None => m.slice(self.lo, self.kept.len()).copy_from_slice(&self.kept),
        }
    }
}

static LOGIC: LogicClock = LogicClock::new(RATE);
static PACER: Pacer = Pacer::new();
/// When the race's logic last ran.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
/// The race's logic frames since it started (pictures note what they mix by it).
pub static FRAME: AtomicU64 = AtomicU64::new(0);
/// The game's clock at the race's start (after a replay's savestate): in the race the clock
/// goes on by exactly a logic frame each frame.
static RACE_CLOCK: Mutex<u32> = Mutex::new(0);
/// A picture between logic frames is being drawn.
static PICTURE: AtomicBool = AtomicBool::new(false);

/// `--race-log=1` (scripted tests): pictures and what they mixed, every 10 s of race.
fn race_log() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| recomp::config::env("RACE_LOG").is_some())
}

/// The race runs at the fixed rate: its logic ran less than 250 ms ago.
pub fn in_race() -> bool {
    LAST.lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
}

fn return_address(c: &Cpu) -> u32 {
    mem().rd32(c.r[ESP])
}

/// Whether the race's frame runs its logic this pass (if a tick has passed).
fn logic_runs() -> bool {
    let m = mem();
    let still = m.rd32(STILL.at()) != 0 && m.rd32(MODE.at()) == 2;
    !still && m.rd32(RACE_STATE.at()) == 4
}

/// The time step. Asked by the race's frame while the race runs: the next logic frame of the
/// grid (pictures until it is due), one tick long.
pub fn time_step(c: &mut Cpu) {
    if return_address(c) != AFTER_RACE_STEP.at() || !logic_runs() {
        return call_original(c, TIME_STEP.at());
    }
    input_clock::alive();
    let new = LAST
        .lock()
        .unwrap()
        .is_none_or(|t| t.elapsed() >= Duration::from_millis(250));
    if new {
        LOGIC.reset();
        crate::pictures::forget();
        FRAME.store(0, Ordering::Relaxed);
        // a recording's start: the whole game saved, or loaded in a replay
        input_clock::start(c);
        *RACE_CLOCK.lock().unwrap() = mem().rd32(CLOCK_SUM.at());
    } else if input_clock::checkpoint(c) {
        // a replay's checkpoint loaded: the objects stand elsewhere than in the last frame
        crate::pictures::forget();
    }
    LOGIC.frame(|| picture(c), &PACER, frame_limit::min_period());
    crate::pictures::mark("L", FRAME.load(Ordering::Relaxed) as f64);
    *LAST.lock().unwrap() = Some(Instant::now());
    input_clock::logic_frame(LOGIC.frame_time());
    FRAME.fetch_add(1, Ordering::Relaxed);
    // the clock as it is now (the loop read it before the wait), and the last step made
    // exactly a tick before it. Always one tick: after a pause of the port's menu the logic
    // clock jumps ahead, and a long step then made the race jump. (A computer too slow for
    // 36 logic frames a second would see the race slow down instead.)
    let m = mem();
    let ms = guest_call(c, GAME_CLOCK.at(), &[]);
    m.wr32(CLOCK_MS.at(), ms);
    let now = ms as i32 as f64 * TICKS_PER_MS;
    let mut last = now - 1.0;
    while now - last < 1.0 {
        last = last.next_down();
    }
    wr64(LAST_TICKS.at(), last);
    // the trains: one move a logic frame. The clock counts whole ms, a frame is 27.78 of
    // them: from 27 or 28 ms the trains got 0.97 or 1.01 ticks, and every ninth frame or so
    // moved twice, the next not at all (they jerked back and forth between the pictures).
    // Halfway between two whole ticks, a frame's tick or so always gives one move (a wait
    // stays as long).
    let due = rd64(TRAIN_DUE.at());
    wr64(TRAIN_DUE.at(), due.floor() + 0.5);
    call_original(c, TIME_STEP.at());
}

fn rd64(a: u32) -> f64 {
    let m = mem();
    f64::from_bits(m.rd32(a) as u64 | (m.rd32(a + 4) as u64) << 32)
}

fn wr64(a: u32, v: f64) {
    let m = mem();
    m.wr32(a, v.to_bits() as u32);
    m.wr32(a + 4, (v.to_bits() >> 32) as u32);
}

/// The game's clock. In the race it is the race's start plus its logic frames, whatever the
/// computer's speed: a replay sees the same times as its recording (the race keeps times from
/// it). Elsewhere it goes on with the real time from there.
pub fn game_clock(c: &mut Cpu) {
    call_original(c, GAME_CLOCK.at());
    if in_race() {
        let frames = FRAME.load(Ordering::Relaxed);
        let ms = *RACE_CLOCK.lock().unwrap() + (frames * 1000 / RATE as u64) as u32;
        mem().wr32(CLOCK_SUM.at(), ms);
        c.r[EAX] = ms;
    }
}

/// The present. The race frame's own, before its drawing, shows the picture drawn last:
/// skipped while pictures come between frames (each drawing is shown at once).
pub fn present(c: &mut Cpu) {
    if return_address(c) == AFTER_EARLY_PRESENT.at() && in_race() {
        c.r[ESP] += 4;
        return;
    }
    call_original(c, PRESENT.at());
}

/// The race's drawing: a logic frame's own (it notes where everything is), shown at once.
pub fn race_draw(c: &mut Cpu) {
    if return_address(c) != AFTER_RACE_DRAW.at() || !in_race() {
        return call_original(c, RACE_DRAW.at());
    }
    let frame = FRAME.load(Ordering::Relaxed);
    crate::pictures::noted(frame);
    if race_log() && frame > 0 && frame % 360 == 0 {
        use crate::pictures::{DRAWN, MIXED};
        let (d, x) = (DRAWN.swap(0, Ordering::Relaxed), MIXED.swap(0, Ordering::Relaxed));
        eprintln!(
            "race frame {frame}: {:.2} pictures a logic frame, {:.1} objects mixed in each",
            d as f64 / 360.0,
            x as f64 / d.max(1) as f64
        );
        use crate::gpu::{BATCHES, LISTS, TRIS};
        let l = LISTS.swap(0, Ordering::Relaxed).max(1) as f64;
        let (b, t) = (BATCHES.swap(0, Ordering::Relaxed), TRIS.swap(0, Ordering::Relaxed));
        eprintln!(
            "race frame {frame}: {:.1} batches, {:.0} triangles a list",
            b as f64 / l,
            t as f64 / l
        );
        let (dr, rd) = (crate::gpu::DRAW_US.swap(0, Ordering::Relaxed), crate::gpu::READ_US.swap(0, Ordering::Relaxed));
        eprintln!(
            "  picture {:.2} ms; a list: GPU draw {:.2} ms, read back {:.2} ms",
            360.0 * 1000.0 / 36.0 / d.max(1) as f64,
            dr as f64 / 1000.0 / l,
            rd as f64 / 1000.0 / l
        );
    }
    let alpha = LOGIC.alpha(PACER.next_shown());
    crate::pictures::draw(alpha, || call_original(c, RACE_DRAW.at()));
    let regs = tween::save(c);
    guest_call(c, PRESENT.at(), &[]);
    tween::restore(c, &regs);
}

/// A picture between logic frames: the race drawn and shown again, everything it changed in
/// the game's static data put back (no other guest thread runs meanwhile).
fn picture(c: &mut Cpu) {
    input_clock::alive();
    let regs = tween::save(c);
    let saved = STATICS.save();
    PICTURE.store(true, Ordering::Relaxed);
    hold_turn(true);
    let alpha = LOGIC.alpha(PACER.next_shown());
    // the time step: one tick (as the logic frames' drawing gets it)
    let dt = 1.0f64.to_bits();
    let heap = HEAP.lock().unwrap().save();
    crate::pictures::draw(alpha, || {
        guest_call(c, RACE_DRAW.at(), &[dt as u32, (dt >> 32) as u32]);
    });
    HEAP.lock().unwrap().restore(heap);
    guest_call(c, PRESENT.at(), &[]);
    hold_turn(false);
    PICTURE.store(false, Ordering::Relaxed);
    STATICS.restore(saved);
    tween::restore(c, &regs);
}

/// The flip: each picture waits for its turn (vsync and the limit chosen). In a picture between
/// frames no other guest thread may run: the wait keeps the turn.
pub fn flip(c: &mut Cpu) {
    crate::pictures::mark("E", 0.0);
    if PICTURE.load(Ordering::Relaxed) {
        frame_limit::pace(&PACER, Duration::ZERO);
    } else {
        without_turn(|| frame_limit::pace(&PACER, Duration::ZERO));
    }
    crate::pictures::mark("P", 0.0);
    call_original(c, FLIP.at());
    crate::pictures::mark("Q", 0.0);
}

/// The menu's rows for the pictures' pace.
pub fn options() -> [Row; 2] {
    [options::vsync(), options::max_fps()]
}
