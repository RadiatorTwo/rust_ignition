//! `RUSTIGNITION_GPU_CHECK=<dir>`: each list the GPU would draw is drawn by both renderers,
//! the software's shown. The share of pixels that differ is logged every 2 s. Every 10 s both
//! pictures and their difference are written to `dir` (PGM, the indices as grey), with the
//! places where a whole 5x5 block differs and the triangles over them (a missing or wrongly
//! read primitive shows there; single pixels differ at edges and where the game's perspective
//! is linear over 16 pixels).

use super::scene::{Scene, Vertex};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub fn dir() -> Option<&'static str> {
    static DIR: OnceLock<Option<String>> = OnceLock::new();
    DIR.get_or_init(|| recomp::config::env("GPU_CHECK")).as_deref()
}

struct State {
    logged: Instant,
    written: Instant,
    differ: u64,
    pixels: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Compare the software's picture `sw` with the GPU's `gpu` (w x h, rows `pitch` apart).
pub fn compare(dir: &str, sw: &[u8], gpu: &[u8], pitch: u32, w: u32, h: u32, scene: &Scene) {
    let (pw, wu) = (pitch as usize, w as usize);
    let mut mask = vec![0u8; wu * h as usize];
    let mut differ = 0;
    for y in 0..h as usize {
        let (a, b) = (&sw[y * pw..][..wu], &gpu[y * pw..][..wu]);
        for x in 0..wu {
            if a[x] != b[x] {
                differ += 1;
                mask[y * wu + x] = 255;
            }
        }
    }
    let mut st = STATE.lock().unwrap();
    let now = Instant::now();
    let s = st.get_or_insert(State {
        logged: now,
        written: now - Duration::from_secs(10),
        differ: 0,
        pixels: 0,
    });
    s.differ += differ;
    s.pixels += wu as u64 * h as u64;
    if now.duration_since(s.logged) >= Duration::from_secs(2) {
        let share = s.differ as f64 * 100.0 / s.pixels.max(1) as f64;
        eprintln!("gpu check: {share:.3}% of pixels differ");
        (s.logged, s.differ, s.pixels) = (now, 0, 0);
    }
    if now.duration_since(s.written) < Duration::from_secs(10) {
        return;
    }
    s.written = now;
    let t = win32::platform::kernel32::start_time().elapsed().as_millis();
    let path = |k: &str| format!("{dir}/{t:06}_{k}.pgm");
    pgm(&path("sw"), w, h, |y| &sw[y * pw..][..wu]);
    pgm(&path("gpu"), w, h, |y| &gpu[y * pw..][..wu]);
    pgm(&path("diff"), w, h, |y| &mask[y * wu..][..wu]);
    blocks(sw, gpu, &mask, pitch, w, h, scene);
}

/// Log a few places where a whole 5x5 block differs, and the triangles over each.
fn blocks(sw: &[u8], gpu: &[u8], mask: &[u8], pitch: u32, w: u32, h: u32, scene: &Scene) {
    let wu = w as usize;
    let mut found = 0;
    for y in (2..(h as usize).saturating_sub(2)).step_by(16) {
        for x in (2..wu.saturating_sub(2)).step_by(16) {
            let all = (0..5).all(|dy| (0..5).all(|dx| mask[(y + dy - 2) * wu + x + dx - 2] != 0));
            if !all {
                continue;
            }
            let at = y * pitch as usize + x;
            eprintln!("gpu check: ({x},{y}) software {} gpu {}", sw[at], gpu[at]);
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            for (k, tri) in scene.tris.iter().enumerate() {
                if inside(tri.v, px, py) {
                    let vs: Vec<String> = tri.v.iter().map(corner).collect();
                    eprintln!(
                        "gpu check:   triangle {k} type {:#x} page {:#x} table {:#x}: {}",
                        tri.kind,
                        tri.page,
                        tri.table,
                        vs.join(" ")
                    );
                }
            }
            found += 1;
            if found == 6 {
                return;
            }
        }
    }
}

fn inside([a, b, c]: [Vertex; 3], px: f32, py: f32) -> bool {
    let e = |p: Vertex, q: Vertex| (q.x - p.x) * (py - p.y) - (q.y - p.y) * (px - p.x);
    let (e0, e1, e2) = (e(a, b), e(b, c), e(c, a));
    (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0)
}

fn corner(v: &Vertex) -> String {
    format!(
        "({:.1},{:.1} uv {:.1},{:.1} w {} colour {})",
        v.x, v.y, v.u, v.v, v.w, v.color
    )
}

/// A grey picture of `h` rows of `w` bytes.
fn pgm<'a>(path: &str, w: u32, h: u32, row: impl Fn(usize) -> &'a [u8]) {
    let mut out = format!("P5 {w} {h} 255\n").into_bytes();
    for y in 0..h as usize {
        out.extend_from_slice(row(y));
    }
    let _ = std::fs::write(path, out);
}
