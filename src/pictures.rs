//! What moves in a race, put between its last two logic frames while a picture is drawn
//! (recomp_kit GUIDE 8b, step 3). Every picture, the logic frame's own too, shows the race a
//! little more than a frame late (`LogicClock::alpha`): what moves is set to its place at that
//! time for the drawing and put back after it, so the logic only ever sees its own values.
//!
//! - Objects: the world's things the renderer draws (cars as a body, four wheels and a shadow,
//!   and whatever else moves), records of 0x2a bytes in a grid. The logic places them
//!   (0x446eb0) and moves them (0x446f30) with whole world units at +0xc, +0x10, +0x14 and
//!   three turns at +0x18, +0x1a, +0x1c (16 bits, 3600 a full turn: tenths of a degree). The car records' own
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

/// The visible objects' points into the view (cdecl, no arguments): the view [0x63c5f0]
/// (its camera's place, doubles at +0, +8, +0x10), its visible objects (count +0x60, list
/// [0x63c5cc]), per object 8 bytes at [0x63c5fc] (its model and its points), the points (12
/// bytes each) from [0x63c5ec] on, their count at +0x5c.
pub const OBJECTS_TO_VIEW: Us = Us(0x449e70);
const VIEW: Us = Us(0x63c5f0);
const VISIBLE: Us = Us(0x63c5cc);
const VISIBLE_OUT: Us = Us(0x63c5fc);
const POINTS: Us = Us(0x63c5ec);

/// The players' cameras: a pointer to records of 0xc8 bytes, one a player.
const CAMERAS: Us = Us(0x5daff4);
const CAMERA_SIZE: u32 = 0xc8;
/// The players in the race.
const PLAYERS: Us = Us(0x6192f0);

/// A camera's doubles that the drawing reads (and those beside them, their other mode): turns
/// in degrees (`DEGREES`), radians (`RADIANS`) or tenths of a degree (`TENTHS`), the rest
/// places and distances.
const CAMERA_FIELDS: [u32; 15] = [
    0x0, 0x8, 0x28, 0x30, 0x38, 0x40, 0x48, 0x68, 0x70, 0x78, 0x80, 0x88, 0x90, 0x98, 0xa0,
];
const DEGREES: [u32; 3] = [0x0, 0x40, 0x48];
const RADIANS: [u32; 2] = [0x8, 0x28];
/// The heading the race's drawing turns the view by (0x436deb: +0x68 forward, +0x70 the rear
/// view), 0..3600: 450 degrees less the turn at +0x8, and that plus half a turn. Taken for
/// places, the step from 3599 to 0 was a jump: for that logic frame the view showed the
/// newest heading at once (the camera twitched in curves, each time it turned past north).
const TENTHS: [u32; 2] = [0x68, 0x70];

/// The most an object moves in a logic frame to be interpolated (world units): more is a
/// jump (a car put back on the track).
const MAX_STEP: i64 = 400;
/// An object's full turn: its turns are tenths of a degree, 0..3599 (taken for 4096 they
/// were put between frames the long way at 0: cars spun by ~50 degrees for a frame).
const FULL_TURN: i32 = 3600;
/// The most an object turns in a logic frame to have that turn interpolated (an eighth).
const MAX_TURN: i32 = FULL_TURN / 8;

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

/// What the places of objects put between frames lack to the exact ones, while a picture is
/// drawn (`objects_to_view`).
static FRACS: Mutex<Option<HashMap<u32, [f64; 3]>>> = Mutex::new(None);

/// Objects' places are whole units, the camera's are not: an object put between frames in
/// whole units stood up to half a unit off, another way each picture (the car shook against
/// the road by several pixels and looked blurred). The game takes the camera's fraction into
/// the points (1/4096), so objects with a fraction of their own are put into the view with
/// the camera moved by it the other way: in runs of the same fraction, the rest at once.
pub fn objects_to_view(c: &mut Cpu) {
    put_into_view(c);
    // the points of this pass, before a later one writes over them
    crate::gpu::points_made();
}

fn put_into_view(c: &mut Cpu) {
    let fracs = FRACS.lock().unwrap().take().unwrap_or_default();
    let m = mem();
    let view = m.rd32(VIEW.at());
    let n = if view == 0 { 0 } else { m.rd32(view + 0x60) };
    let list = m.rd32(VISIBLE.at());
    let frac_of = |k: u32| {
        fracs
            .get(&m.rd32(list + 4 * k))
            .copied()
            .unwrap_or([0.0; 3])
    };
    if fracs.is_empty() || (0..n).all(|k| frac_of(k) == [0.0; 3]) {
        *FRACS.lock().unwrap() = Some(fracs);
        return call_original(c, OBJECTS_TO_VIEW.at());
    }
    let (out, points) = (m.rd32(VISIBLE_OUT.at()), m.rd32(POINTS.at()));
    let cam: [f64; 3] = std::array::from_fn(|k| rd64(view + 8 * k as u32));
    let esp = c.r[ESP];
    let mut done = 0;
    let mut k = 0;
    while k < n {
        let f = frac_of(k);
        let mut end = k + 1;
        while end < n && frac_of(end) == f {
            end += 1;
        }
        m.wr32(VISIBLE.at(), list + 4 * k);
        m.wr32(VISIBLE_OUT.at(), out + 8 * k);
        m.wr32(POINTS.at(), points + 12 * done);
        m.wr32(view + 0x60, end - k);
        for j in 0..3 {
            wr64(view + 8 * j as u32, cam[j] - f[j]);
        }
        // the original returns to our copy of the return address
        c.r[ESP] = esp - 4;
        m.wr32(esp - 4, m.rd32(esp));
        call_original(c, OBJECTS_TO_VIEW.at());
        c.r[ESP] = esp;
        done += m.rd32(view + 0x5c);
        k = end;
    }
    m.wr32(VISIBLE.at(), list);
    m.wr32(VISIBLE_OUT.at(), out);
    m.wr32(POINTS.at(), points);
    m.wr32(view + 0x60, n);
    m.wr32(view + 0x5c, done);
    for j in 0..3 {
        wr64(view + 8 * j as u32, cam[j]);
    }
    c.r[ESP] += 4;
    *FRACS.lock().unwrap() = Some(fracs);
}

/// Out of the race: nothing to interpolate from.
pub fn forget() {
    MOVED.lock().unwrap().clear();
    *STATE.lock().unwrap() = None;
}

/// An object's pose at `t` of the way from `a` to `b` and what its place lacks to the exact
/// one (whole units: -0.5..0.5 each); None for a jump of its place.
fn mix_pose(a: &Pose, b: &Pose, t: f64) -> Option<(Pose, [f64; 3])> {
    let d: [i64; 3] = std::array::from_fn(|k| b.at[k] as i64 - a.at[k] as i64);
    if d.iter().any(|v| v.abs() > MAX_STEP) {
        return None;
    }
    let exact: [f64; 3] = std::array::from_fn(|k| d[k] as f64 * t);
    let at = std::array::from_fn(|k| a.at[k] + exact[k].round() as i32);
    let frac = std::array::from_fn(|k| exact[k] - exact[k].round());
    let mut turn = [0i16; 3];
    for k in 0..3 {
        let (x, y) = (a.turn[k] as i32, b.turn[k] as i32);
        // the short way: a full turn left out
        let d = (y - x + FULL_TURN / 2).rem_euclid(FULL_TURN) - FULL_TURN / 2;
        if d.abs() > MAX_TURN {
            // a wheel at speed (more than an eighth of a turn a frame): which way it turned
            // cannot be told, so it shows the newest turn. The place is still put between
            // (taking the whole pose made wheels jump against the body: the car flickered)
            turn[k] = b.turn[k];
            continue;
        }
        let v = x + (d as f64 * t).round() as i32;
        // in the range the two values are in: 0..3599 stays there
        turn[k] = if (0..FULL_TURN).contains(&x) && (0..FULL_TURN).contains(&y) {
            v.rem_euclid(FULL_TURN) as i16
        } else {
            v as i16
        };
    }
    Some((Pose { at, turn }, frac))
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
        } else if TENTHS.contains(&f) {
            3600.0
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
        let v = a[k] + d * t;
        // kept in the game's range, 0..3600
        if TENTHS.contains(&f) { v.rem_euclid(full) } else { v }
    })
}

/// `--picture-log=file` (scripted tests): for each picture the time it was drawn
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
/// `--picture-log`: a line `tag time value` (L: logic frame, E: picture drawn, P: its turn
/// came, Q: handed to the present thread), and the present thread's stages before it.
pub fn mark(tag: &str, v: f64) {
    if let Some(path) = picture_log() {
        use std::io::Write;
        let t = t0().elapsed().as_secs_f64() * 1000.0;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        use win32::platform::gl::{PRESENT_LOG, PRESENT_MARKS};
        PRESENT_LOG.store(true, Ordering::Relaxed);
        for (k, s) in std::mem::take(&mut *PRESENT_MARKS.lock().unwrap()) {
            let st = s.saturating_duration_since(t0()).as_secs_f64() * 1000.0;
            let _ = writeln!(f, "{} {st:.3} 0", k as char);
        }
        let _ = writeln!(f, "{tag} {t:.3} {v:.3}");
    }
}

fn t0() -> std::time::Instant {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *T0.get_or_init(std::time::Instant::now)
}

pub fn draw(alpha: Option<u32>, f: impl FnOnce()) {
    let mut objects = Vec::new();
    let mut cams = Vec::new();
    let mut fracs = HashMap::new();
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
                if let Some((p, frac)) = mix_pose(&prev, &h.cur, t) {
                    write_pose(o, &p);
                    objects.push((o, now));
                    if frac != [0.0; 3] {
                        fracs.insert(o, frac);
                    }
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
        let t = t0().elapsed().as_secs_f64() * 1000.0;
        let cam = cameras().first().map_or(0.0, |&c| rd64(c + 0x78));
        let obj = STATE
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|s| s.objects.keys().min().copied())
            .map_or(0.0, |o| read_pose(o).at[0] as f64 + fracs.get(&o).map_or(0.0, |f| f[0]));
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        let _ = writeln!(f, "D {t:.3} {} {cam:.3} {obj:.3}", alpha.unwrap_or(999));
    }
    DRAWN.fetch_add(1, Ordering::Relaxed);
    MIXED.fetch_add(objects.len() as u64, Ordering::Relaxed);
    *FRACS.lock().unwrap() = Some(fracs);
    DRAWING.store(true, Ordering::Relaxed);
    f();
    DRAWING.store(false, Ordering::Relaxed);
    *FRACS.lock().unwrap() = None;
    for (o, p) in objects {
        write_pose(o, &p);
    }
    for (c, v) in cams {
        write_camera(c, &v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(f: u32) -> usize {
        CAMERA_FIELDS.iter().position(|&x| x == f).unwrap()
    }

    #[test]
    fn heading_in_tenths_turns_past_north() {
        let (mut a, mut b) = ([0.0; 15], [0.0; 15]);
        let k = field(0x68);
        (a[k], b[k]) = (3590.0, 10.0);
        assert!((mix_camera(&a, &b, 0.25)[k] - 3595.0).abs() < 1e-9);
        assert!((mix_camera(&a, &b, 0.75)[k] - 5.0).abs() < 1e-9);
        (a[k], b[k]) = (10.0, 3590.0);
        assert!((mix_camera(&a, &b, 0.75)[k] - 3595.0).abs() < 1e-9);
    }

    #[test]
    fn place_still_jumps() {
        let (a, mut b) = ([0.0; 15], [0.0; 15]);
        let k = field(0x78);
        b[k] = 1000.0;
        assert_eq!(mix_camera(&a, &b, 0.5)[k], 1000.0);
    }
}
