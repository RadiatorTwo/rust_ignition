//! A list of the game's primitives read into triangles for the GPU.

use win32::platform::mem;

/// One corner: place in pixels, texture place in texels and w (the depth for perspective
/// textures, 1 for affine ones and flat colours), the texture page's layer (or -1), a flat
/// colour (or -1), the blend table's layer (or -1). Layers are set once the pages are uploaded.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub w: f32,
    pub page: f32,
    pub color: f32,
    pub table: f32,
}

/// A triangle and the pages it reads (guest addresses of the texture and the blend table, 0
/// for none).
pub struct Tri {
    /// the primitive's type
    pub kind: u32,
    pub v: [Vertex; 3],
    pub page: u32,
    pub table: u32,
}

pub struct Scene {
    pub tris: Vec<Tri>,
    /// x0, y0, x1, y1, inclusive
    pub clip: [i32; 4],
}

/// 24.8 fixed point.
fn fx(v: u32) -> f32 {
    v as i32 as f32 / 256.0
}

/// 16.16 fixed point times `v` (the game's `imul`, the product's middle 32 bits).
fn mul(a: u32, v: u32) -> i32 {
    ((a as i32 as i64 * v as i32 as i64) >> 16) as i32
}

/// A flat rectangle (x0, y0, x1, y1 in pixels, exclusive ends) of `color`, through `table`
/// (0 for none) as two triangles.
fn rect(tris: &mut Vec<Tri>, kind: u32, r: [f32; 4], color: u32, table: u32) {
    let corner = |x: f32, y: f32| Vertex {
        x,
        y,
        w: 1.0,
        color: color as f32,
        ..Default::default()
    };
    let [a, b, c, d] = [
        corner(r[0], r[1]),
        corner(r[2], r[1]),
        corner(r[0], r[3]),
        corner(r[2], r[3]),
    ];
    tris.push(Tri { kind, v: [a, b, c], page: 0, table });
    tris.push(Tri { kind, v: [b, c, d], page: 0, table });
}

impl Scene {
    /// The list's primitives (`list`: the pointers), in its clip rectangle; `shades` the list's
    /// colour table (header +0xc, the background's colour is in it).
    pub fn read(list: u32, clip: [i32; 4], shades: u32) -> Scene {
        let m = mem();
        let mut tris = Vec::new();
        let mut p = list;
        loop {
            let e = m.rd32(p);
            p += 4;
            if e == 0 {
                break;
            }
            let w = |k: u32| m.rd32(e + 4 * k);
            let t = w(0);
            match t {
                // affine textured triangle: x, y x3; a record of the texture places (u, v x3,
                // 8.8); the texture page; 0x12 a blend table
                0x11 | 0x12 => {
                    let uv = w(7);
                    let table = if t == 0x12 { w(9) } else { 0 };
                    let corner = |k: u32| Vertex {
                        x: fx(w(1 + 2 * k)),
                        y: fx(w(2 + 2 * k)),
                        u: fx(m.rd32(uv + 8 * k)),
                        v: fx(m.rd32(uv + 8 * k + 4)),
                        w: 1.0,
                        color: -1.0,
                        ..Default::default()
                    };
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: w(8), table });
                }
                // flat blended triangle: x, y x3, a colour, the blend table
                0x13 => {
                    let color = (w(7) & 0xff) as f32;
                    let corner = |k: u32| Vertex {
                        x: fx(w(1 + 2 * k)),
                        y: fx(w(2 + 2 * k)),
                        w: 1.0,
                        color,
                        ..Default::default()
                    };
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: 0, table: w(8) });
                }
                // perspective textured triangle: the texture page; x, y, z x3; u, v x3 (8.8);
                // 0x15 a blend table
                0x14 | 0x15 => {
                    let table = if t == 0x15 { w(17) } else { 0 };
                    let corner = |k: u32| {
                        let z = w(4 + 3 * k) as i32;
                        Vertex {
                            x: fx(w(2 + 3 * k)),
                            y: fx(w(3 + 3 * k)),
                            u: fx(w(11 + 2 * k)),
                            v: fx(w(12 + 2 * k)),
                            w: if z > 0 { z as f32 } else { 1.0 },
                            color: -1.0,
                            ..Default::default()
                        }
                    };
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: w(1), table });
                }
                // flat triangle: x, y, z x3, a colour
                0x0f => {
                    let color = (w(10) & 0xff) as f32;
                    let corner = |k: u32| Vertex {
                        x: fx(w(1 + 3 * k)),
                        y: fx(w(2 + 3 * k)),
                        w: 1.0,
                        color,
                        ..Default::default()
                    };
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: 0, table: 0 });
                }
                // the clip rectangle filled (the background): its colour from the list's
                // table, at (byte +4) << 8 | (word +8) >> 8
                0x00 => {
                    let at = (w(2) >> 8) & !0xff00 | (w(1) & 0xff) << 8;
                    let color = m.rd8(shades.wrapping_add(at)) as u32;
                    let r = [clip[0], clip[1], clip[2] + 1, clip[3] + 1].map(|v| v as f32);
                    rect(&mut tris, t, r, color, 0);
                }
                // a dot: x, y (24.8), a colour, its blend table
                0x02 => {
                    let (x, y) = ((w(1) as i32 >> 8) as f32, (w(2) as i32 >> 8) as f32);
                    rect(&mut tris, t, [x, y, x + 1.0, y + 1.0], w(3) & 0xff, w(4));
                }
                // a sprite: its record (anchor x, y; u0, v0, u1, v1 (8.8); the texture page;
                // the blend table), a 2x2 matrix (16.16: a, b, c, d), its place (24.8). The
                // corners: place - anchor through the matrix, then the width along (a, b) and
                // the height along (c, d); drawn as two blended triangles (0x455648).
                0x07 => {
                    let (r, mx) = (w(1), w(2));
                    let rec = |k: u32| m.rd32(r + 4 * k);
                    let [a, b, c, d] = [0, 1, 2, 3].map(|k| m.rd32(mx + 4 * k));
                    let (ax, ay) = (rec(0).wrapping_neg(), rec(1).wrapping_neg());
                    let (u0, v0, u1, v1) = (rec(2), rec(3), rec(4), rec(5));
                    let (wd, ht) = (u1.wrapping_sub(u0), v1.wrapping_sub(v0));
                    let p0x = mul(ax, a) + mul(ay, c) + w(3) as i32;
                    let p0y = mul(ax, b) + mul(ay, d) + w(4) as i32;
                    let (wx, wy) = (mul(wd, a), mul(wd, b));
                    let (hx, hy) = (mul(ht, c), mul(ht, d));
                    let corner = |x: i32, y: i32, u: u32, v: u32| Vertex {
                        x: x as f32 / 256.0,
                        y: y as f32 / 256.0,
                        u: fx(u),
                        v: fx(v),
                        w: 1.0,
                        color: -1.0,
                        ..Default::default()
                    };
                    let pa = corner(p0x, p0y, u0, v0);
                    let pb = corner(p0x + wx, p0y + wy, u1, v0);
                    let pc = corner(p0x + hx, p0y + hy, u0, v1);
                    let pd = corner(p0x + wx + hx, p0y + wy + hy, u1, v1);
                    let (page, table) = (rec(6), rec(7));
                    tris.push(Tri { kind: t, v: [pa, pb, pc], page, table });
                    tris.push(Tri { kind: t, v: [pb, pc, pd], page, table });
                }
                _ => missing(t),
            }
        }
        Scene { tris, clip }
    }
}

/// A type not drawn yet: named once.
fn missing(t: u32) {
    static SEEN: std::sync::Mutex<[bool; 64]> = std::sync::Mutex::new([false; 64]);
    let mut s = SEEN.lock().unwrap();
    if let Some(seen) = s.get_mut(t as usize & 63).filter(|s| !**s) {
        *seen = true;
        eprintln!("gpu: primitive type {t:#x} not drawn yet");
    }
}
