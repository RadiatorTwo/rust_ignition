//! What moves in a race, put between its last two logic frames while a picture is drawn
//! (recomp_kit GUIDE 8b, step 3). Every picture, the logic frame's own too, shows the race a
//! little more than a frame late (`LogicClock::alpha`): what moves is set to its place at that
//! time for the drawing and put back after it, so the logic only ever sees its own values.
//!
//! - Objects: the world's things the renderer draws (cars as a body, four wheels and a shadow,
//!   and whatever else moves), records of 0x2a bytes in a grid. The logic places them
//!   (0x446eb0) and moves them (0x446f30) with whole world units at +0xc, +0x10, +0x14 and
//!   three turns at +0x18, +0x1a, +0x1c (16 bits, 4096 a full turn). The car records' own
//!   values (doubles) are not drawn.
//! - The camera of each player (`CAMERAS`, records of 0xc8 bytes), doubles the drawing reads
//!   directly: its place and turns.

use recomp::rt::{Cpu, ESP, call_original};
use recomp::ver::Us;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use win32::platform::mem;
use win32::platform::tween::Hist;

/// An object put into the world's grid (argument: a record, the object at +0).
pub const OBJECT_PLACE: Us = Us(0x446eb0);
/// An object moved (argument: a record with the object at +0, its new place and turn after).
pub const OBJECT_MOVE: Us = Us(0x446f30);

/// The players' cameras: a pointer to records of 0xc8 bytes, one a player.
const CAMERAS: Us = Us(0x5daff4);
const CAMERA_SIZE: u32 = 0xc8;
/// The players in the race.
const PLAYERS: Us = Us(0x6192f0);

/// A camera's doubles that the drawing reads (and those beside them, their other mode): turns
/// in degrees (`DEGREES`) or radians (`RADIANS`), the rest places and distances.
const CAMERA_FIELDS: [u32; 15] = [
    0x0, 0x8, 0x28, 0x30, 0x38, 0x40, 0x48, 0x68, 0x70, 0x78, 0x80, 0x88, 0x90, 0x98, 0xa0,
];
const DEGREES: [u32; 3] = [0x0, 0x40, 0x48];
const RADIANS: [u32; 2] = [0x8, 0x28];

/// The most an object moves in a logic frame to be interpolated (world units): more is a
/// jump (a car put back on the track).
const MAX_STEP: i64 = 400;
/// The most an object turns in a logic frame (of 4096).
const MAX_TURN: i32 = 512;

/// Objects placed or moved by the logic since the last logic frame was noted.
static MOVED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The race is being drawn: objects placed then are the drawing's own.
static DRAWING: AtomicBool = AtomicBool::new(false);

/// An object's place and turns.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Pose {
    at: [i32; 3],
    turn: [i16; 3],
}

fn read_pose(o: u32) -> Pose {
    let m = mem();
    Pose {
        at: std::array::from_fn(|k| m.rd32(o + 0xc + 4 * k as u32) as i32),
        turn: std::array::from_fn(|k| m.rd16(o + 0x18 + 2 * k as u32) as i16),
    }
}

fn write_pose(o: u32, p: &Pose) {
    let m = mem();
    for k in 0..3 {
        m.wr32(o + 0xc + 4 * k as u32, p.at[k] as u32);
        m.wr16(o + 0x18 + 2 * k as u32, p.turn[k] as u16);
    }
}

/// A camera's fields (`CAMERA_FIELDS`).
type Camera = [f64; 15];

fn rd64(a: u32) -> f64 {
    let m = mem();
    f64::from_bits(m.rd32(a) as u64 | (m.rd32(a + 4) as u64) << 32)
}

fn wr64(a: u32, v: f64) {
    let m = mem();
    m.wr32(a, v.to_bits() as u32);
    m.wr32(a + 4, (v.to_bits() >> 32) as u32);
}

fn read_camera(c: u32) -> Camera {
    CAMERA_FIELDS.map(|f| rd64(c + f))
}

fn write_camera(c: u32, v: &Camera) {
    for (k, &f) in CAMERA_FIELDS.iter().enumerate() {
        wr64(c + f, v[k]);
    }
}

#[derive(Default)]
struct State {
    objects: HashMap<u32, Hist<Pose>>,
    cameras: HashMap<u32, Hist<Camera>>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn note_object(c: &Cpu) {
    if !DRAWING.load(Ordering::Relaxed) {
        let m = mem();
        let obj = m.rd32(m.rd32(c.r[ESP] + 4));
        MOVED.lock().unwrap().push(obj);
    }
}

pub fn object_place(c: &mut Cpu) {
    note_object(c);
    call_original(c, OBJECT_PLACE.at());
}

pub fn object_move(c: &mut Cpu) {
    note_object(c);
    call_original(c, OBJECT_MOVE.at());
}

fn cameras() -> Vec<u32> {
    let m = mem();
    let base = m.rd32(CAMERAS.at());
    let n = m.rd32(PLAYERS.at()).min(8);
    if base == 0 {
        return Vec::new();
    }
    (0..n).map(|k| base + k * CAMERA_SIZE).collect()
}

/// After logic frame `frame` (at its own drawing): where everything is. Objects not moved in
/// the frame stand still (or are gone): they are left alone.
pub fn noted(frame: u64) {
    let mut moved = std::mem::take(&mut *MOVED.lock().unwrap());
    moved.sort_unstable();
    moved.dedup();
    let mut s = STATE.lock().unwrap();
    let old = s.take().unwrap_or_default();
    let objects = moved
        .into_iter()
        .map(|o| (o, Hist::note(old.objects.get(&o), frame, read_pose(o))))
        .collect();
    let cameras = cameras()
        .into_iter()
        .map(|c| (c, Hist::note(old.cameras.get(&c), frame, read_camera(c))))
        .collect();
    *s = Some(State { objects, cameras });
}

/// Out of the race: nothing to interpolate from.
pub fn forget() {
    MOVED.lock().unwrap().clear();
    *STATE.lock().unwrap() = None;
}

/// An object's pose at `t` of the way from `a` to `b`; None for a jump.
fn mix_pose(a: &Pose, b: &Pose, t: f64) -> Option<Pose> {
    let d: [i64; 3] = std::array::from_fn(|k| b.at[k] as i64 - a.at[k] as i64);
    if d.iter().any(|v| v.abs() > MAX_STEP) {
        return None;
    }
    let at = std::array::from_fn(|k| a.at[k] + (d[k] as f64 * t).round() as i32);
    let mut turn = [0i16; 3];
    for k in 0..3 {
        let (x, y) = (a.turn[k] as i32, b.turn[k] as i32);
        // the short way: a turn of 4096 (and the 16 bits' own wrap) left out
        let d = (y - x + 2048).rem_euclid(4096) - 2048;
        if d.abs() > MAX_TURN {
            return None;
        }
        let v = x + (d as f64 * t).round() as i32;
        // in the range the two values are in: 0..4095 stays there
        turn[k] = if (0..4096).contains(&x) && (0..4096).contains(&y) {
            v.rem_euclid(4096) as i16
        } else {
            v as i16
        };
    }
    Some(Pose { at, turn })
}

/// A camera at `t` of the way from `a` to `b`: turns the short way, a field that jumped
/// (a camera switched) at `b`.
fn mix_camera(a: &Camera, b: &Camera, t: f64) -> Camera {
    std::array::from_fn(|k| {
        let f = CAMERA_FIELDS[k];
        let full = if DEGREES.contains(&f) {
            360.0
        } else if RADIANS.contains(&f) {
            std::f64::consts::TAU
        } else {
            0.0
        };
        let mut d = b[k] - a[k];
        if full > 0.0 {
            d = (d + full / 2.0).rem_euclid(full) - full / 2.0;
            if d.abs() > full / 8.0 {
                return b[k];
            }
        } else if d.abs() > MAX_STEP as f64 {
            return b[k];
        }
        a[k] + d * t
    })
}

/// `RUSTIGNITION_PICTURE_LOG=file` (scripted tests): for each picture the time it was drawn
/// (ms), its alpha (999: none), the first camera's x and the first moved object's x.
fn picture_log() -> Option<&'static str> {
    static P: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    P.get_or_init(|| recomp::config::env("PICTURE_LOG")).as_deref()
}

/// Pictures drawn and objects put between frames in them, for the log (`frames::log`).
pub static DRAWN: AtomicU64 = AtomicU64::new(0);
pub static MIXED: AtomicU64 = AtomicU64::new(0);

/// Draw (`f`) with everything at `alpha` / 256 of the way from the last logic frame to the
/// newest, then everything put back.
pub fn draw(alpha: Option<u32>, f: impl FnOnce()) {
    let mut objects = Vec::new();
    let mut cams = Vec::new();
    if let Some(alpha) = alpha {
        let t = alpha as f64 / 256.0;
        let s = STATE.lock().unwrap();
        if let Some(s) = s.as_ref() {
            for (&o, h) in &s.objects {
                let (Some(prev), now) = (h.prev, read_pose(o)) else {
                    continue;
                };
                // only what is still as the logic left it
                if now != h.cur {
                    continue;
                }
                if let Some(p) = mix_pose(&prev, &h.cur, t) {
                    write_pose(o, &p);
                    objects.push((o, now));
                }
            }
            for (&c, h) in &s.cameras {
                let (Some(prev), now) = (h.prev, read_camera(c)) else {
                    continue;
                };
                if now != h.cur {
                    continue;
                }
                write_camera(c, &mix_camera(&prev, &h.cur, t));
                cams.push((c, now));
            }
        }
    }
    if let Some(path) = picture_log() {
        use std::io::Write;
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let t = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0;
        let cam = cameras().first().map_or(0.0, |&c| rd64(c + 0x78));
        let obj = STATE
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|s| s.objects.keys().min().copied())
            .map_or(0, |o| read_pose(o).at[0]);
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        let _ = writeln!(f, "{t:.3} {} {cam:.3} {obj}", alpha.unwrap_or(999));
    }
    DRAWN.fetch_add(1, Ordering::Relaxed);
    MIXED.fetch_add(objects.len() as u64, Ordering::Relaxed);
    DRAWING.store(true, Ordering::Relaxed);
    f();
    DRAWING.store(false, Ordering::Relaxed);
    for (o, p) in objects {
        write_pose(o, &p);
    }
    for (c, v) in cams {
        write_camera(c, &v);
    }
}
