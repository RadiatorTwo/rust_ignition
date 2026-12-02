//! Faces the game's builders would draw wrongly made anew: geometry beside the camera and
//! large faces no longer break up or vanish.
//!
//! The game has no clipping in depth. Its transforms (0x449e70 inline, 0x44a900, 0x44a3d0,
//! 0x44ae20) project a point at x = X / z, y = Y / z (24.8, from the picture's centre), z its
//! distance from the eye; the camera's place lies [0x50ddfc] (40) in front of the eye. A point
//! nearer than that (between eye and camera, or behind the eye) was put at z = 40, far off on
//! its side: its faces were drawn stretched across the picture, or dropped. And the builders
//! dropped every face whose corners' depths add up to 600 or less: faces within about 200 of
//! the eye were not drawn at all (holes in the rocks beside the road).
//!
//! The builders also test which side of a face is turned to the camera with 32-bit products
//! of its corners' places (`side_sum`): a large face overflows them (a face reaching far off
//! the picture; at the port's up to 2160 rows far more often than at the original's 600) and
//! was dropped, or one turned away drawn (a rock's large face missing, the picture behind it
//! showing).
//!
//! Now the transforms keep every point's true z (`patches`: only z = 0 becomes 1, for the
//! division), the builders take faces at any depth, and before the faces become primitives
//! (0x44c1f0, per visible object) an object with such faces gets a mesh of its own: a face
//! with a corner nearer than 40 or whose test can overflow is cut in camera space (X = (x -
//! centre) * z) at a plane close to the eye (`CLIP_PART`) and at a rectangle just outside the
//! picture (`MARGIN`), the texture places along the edges; its triangles turned away are
//! dropped, the others halved while their test can still overflow. The game's builders
//! (0x44bb90 and the others, `BUILDERS`) make the primitives of these faces as of their own.
//! A still object's corners nearer than 40 are taken exactly (`Exact`): the game's points are
//! too rough there.

use recomp::rt::{Cpu, call_original};
use recomp::ver::Us;
use win32::platform::mem;

/// The view's faces into primitives: per visible object ([view + 0x60] of them) its mesh and
/// points from the table [0x63c5fc] (8 bytes each), every face handed to its type's builder
/// (the table 0x49c8e0).
pub const FACES: Us = Us(0x44c1f0);
const VIEW: Us = Us(0x63c5f0);
/// Per visible object: its mesh (vertex count, face count, the vertices 12 bytes each, the
/// faces) and its projected points (x, y 24.8 on the screen, z; 12 bytes each).
const OBJECTS: Us = Us(0x63c5fc);
/// The camera's distance from the eye ([view + 0x88] * 4, set by the transforms): the
/// nearest depth the game projected at.
const NEAR: Us = Us(0x50ddfc);
/// The picture's centre (24.8) the transforms add to X / z and Y / z.
const CENTRE_X: Us = Us(0x4cdbbc);
const CENTRE_Y: Us = Us(0x4cdbe8);

/// Memory of the port's own for the objects' clipped meshes and points, used as a ring: the
/// primitives point into a face's record (its texture places) until the list is drawn, later
/// in the frame; the ring comes round only many frames later.
const ARENA: (u32, u32) = (0x4100_0000, 0x4180_0000);

pub fn on_start() {
    mem().map(ARENA.0, ARENA.1);
}

/// The transforms' `z = max(near, z)` before the divisions by z: z kept, 0 made 1. The
/// builders' `drop the face when its corners' depths add up to 600 or less` (lines: 400):
/// faces wholly within 200 of the camera were not drawn (with no clipping such faces broke up
/// the most), now only those without depth.
pub fn patches() -> Vec<(u32, &'static [u8], &'static [u8])> {
    // test r, r; jnz +1; inc r; nop
    const EDI: &[u8] = &[0x85, 0xff, 0x75, 0x01, 0x47, 0x90];
    const EBX: &[u8] = &[0x85, 0xdb, 0x75, 0x01, 0x43, 0x90];
    // cmp r, imm32 (eax: its short form)
    const fn cmp(r: u8, v: u16) -> [u8; 6] {
        let b = v.to_le_bytes();
        [0x81, r, b[0], b[1], 0, 0]
    }
    const EAX_600: &[u8] = &[0x3d, 0x58, 0x02, 0, 0];
    const EAX_400: &[u8] = &[0x3d, 0x90, 0x01, 0, 0];
    const EAX_0: &[u8] = &[0x3d, 0, 0, 0, 0];
    const ESI_600: &[u8] = &cmp(0xfe, 600);
    const ESI_0: &[u8] = &cmp(0xfe, 0);
    const EDI_600: &[u8] = &cmp(0xff, 600);
    const EDI_0: &[u8] = &cmp(0xff, 0);
    const ECX_600: &[u8] = &cmp(0xf9, 600);
    const ECX_0: &[u8] = &cmp(0xf9, 0);
    const EBX_600: &[u8] = &cmp(0xfb, 600);
    const EBX_0: &[u8] = &cmp(0xfb, 0);
    let table: [(u32, &'static [u8], &'static [u8]); 18] = [
        // cmp edx, edi; jle +2; mov edi, edx
        (0x44a353, &[0x3b, 0xd7, 0x7e, 0x02, 0x8b, 0xfa], EDI),
        // cmp ebx, ebp; jge +2; mov ebx, ebp
        (0x44a881, &[0x3b, 0xdd, 0x7d, 0x02, 0x8b, 0xdd], EBX),
        // cmp edx, edi; jle +2; mov edi, edx
        (0x44add1, &[0x3b, 0xd7, 0x7e, 0x02, 0x8b, 0xfa], EDI),
        // cmp ebp, ebx; jle +2; mov ebx, ebp
        (0x44b2ea, &[0x3b, 0xeb, 0x7e, 0x02, 0x8b, 0xdd], EBX),
        // the triangles' builders
        (0x44b893, ESI_600, ESI_0),
        (0x44baa3, ESI_600, ESI_0),
        (0x44bdac, EAX_600, EAX_0),
        (0x44c4ef, EDI_600, EDI_0),
        (0x44c82b, EDI_600, EDI_0),
        (0x44cc72, EAX_600, EAX_0),
        (0x44d013, ECX_600, ECX_0),
        (0x44d76c, EAX_600, EAX_0),
        (0x44de6d, EBX_600, EBX_0),
        (0x44e3c4, EAX_600, EAX_0),
        (0x44eb12, EAX_600, EAX_0),
        // the lines' builders
        (0x44b6b8, EAX_400, EAX_0),
        (0x44d3c8, EAX_400, EAX_0),
        (0x44d499, EAX_400, EAX_0),
    ];
    table
        .iter()
        .map(|&(a, old, new)| (Us(a).at(), old, new))
        .collect()
}

/// What the builders (0x49c8e0 by the face's type byte) take of a face: its size and the
/// kind of its corners. Types without a builder (0x44b560) end the object's faces.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// one point at +4 (sprites, dots: drawn only beyond a depth of 200)
    Point,
    /// two points at +4, +8 (lines)
    Line,
    /// three points at +4, +8, +0xc, a colour
    Flat,
    /// three points, their texture places at +0x10 (u, v; 3 x 8 bytes), the page at +0x28
    Textured,
}

const BUILDERS: [(u8, u32, Shape); 16] = [
    (0x01, 0x0c, Shape::Point),
    (0x02, 0x0c, Shape::Point),
    (0x07, 0x24, Shape::Point),
    (0x08, 0x24, Shape::Point),
    (0x0b, 0x10, Shape::Line),
    (0x0c, 0x10, Shape::Line),
    (0x0d, 0x18, Shape::Line),
    (0x0f, 0x14, Shape::Flat),
    (0x10, 0x14, Shape::Flat),
    (0x11, 0x2c, Shape::Textured),
    (0x12, 0x2c, Shape::Textured),
    (0x13, 0x2c, Shape::Textured),
    (0x14, 0x14, Shape::Flat),
    (0x15, 0x2c, Shape::Textured),
    (0x16, 0x2c, Shape::Textured),
    (0x17, 0x2c, Shape::Textured),
];

fn builder(t: u8) -> Option<(u32, Shape)> {
    BUILDERS.iter().find(|b| b.0 == t).map(|b| (b.1, b.2))
}

impl Shape {
    /// The bits a builder shifts the corners' places (24.8) right by before its test of the
    /// face's side, (y1 - y0) (x2 - x1) + (y2 - y1) (x0 - x1) in 32 bits: the textured ones
    /// by 4, the flat ones (0x44b770, 0x44b980, 0x44cf00) not at all.
    fn side_shift(self) -> u32 {
        if self == Shape::Textured { 4 } else { 0 }
    }
}

/// What a view's faces are cut by.
struct View {
    /// the camera's distance from the eye: faces with a corner nearer are cut
    near: i32,
    /// the clip plane's depth
    zc: f64,
    /// the picture's centre (24.8)
    centre: [i32; 2],
    /// the guard rectangle (24.8, from the centre): left, top, right, bottom
    guard: [f64; 4],
    /// the view is mirrored ([0x49c9a8]: the test's sum is turned before its sign is taken)
    mirrored: bool,
}

/// A corner in camera space: X, Y as the transforms have them before the division (24.8
/// pixels times z), z, its texture place.
#[derive(Clone, Copy)]
struct Corner {
    x: f64,
    y: f64,
    z: f64,
    uv: [f64; 2],
    /// its point, if it is one of the object's
    point: Option<u32>,
}

impl Corner {
    /// The corner `t` of the way to `b`.
    fn towards(&self, b: &Corner, t: f64) -> Corner {
        let mix = |p: f64, q: f64| p + (q - p) * t;
        Corner {
            x: mix(self.x, b.x),
            y: mix(self.y, b.y),
            z: mix(self.z, b.z),
            uv: [mix(self.uv[0], b.uv[0]), mix(self.uv[1], b.uv[1])],
            point: None,
        }
    }

    /// Its place on the screen (24.8) as the transforms project it.
    fn place(&self, v: &View) -> [i32; 2] {
        [
            (v.centre[0] as f64 + self.x / self.z).round() as i32,
            (v.centre[1] as f64 + self.y / self.z).round() as i32,
        ]
    }
}

/// A corner's distance to the inner side of plane `k`: the clip plane, and the guard
/// rectangle's four sides.
fn distance(k: usize, c: &Corner, v: &View) -> f64 {
    let [l, t, r, b] = v.guard;
    match k {
        0 => c.z - v.zc,
        1 => r * c.z - c.x,
        2 => c.x - l * c.z,
        3 => b * c.z - c.y,
        _ => c.y - t * c.z,
    }
}

/// Pixels beyond the clip rectangle a cut face reaches (its new edges stay out of sight).
const MARGIN: f64 = 64.0;

/// The clip plane at the camera's distance (40) / `CLIP_PART` from the eye. At 40 itself the
/// rock beside the camera was cut open (what lay behind it showed).
const CLIP_PART: f64 = 8.0;

/// A polygon of up to 8 corners: 3, one more for each plane.
struct Poly {
    c: [Corner; 8],
    len: usize,
}

impl Poly {
    fn corners(&self) -> &[Corner] {
        &self.c[..self.len]
    }
}

/// `corners` (a polygon, or a line when `closed` is false) cut at every plane (Sutherland-
/// Hodgman; the corners' order kept: the builders drop faces turned away by it).
fn cut(corners: &[Corner], closed: bool, v: &View) -> Poly {
    let mut poly = Poly {
        c: [corners[0]; 8],
        len: corners.len(),
    };
    poly.c[..corners.len()].copy_from_slice(corners);
    for plane in 0..5 {
        let d = |c: &Corner| distance(plane, c, v);
        let len = poly.len;
        if len == 0 {
            break;
        }
        let edges = if closed { len } else { len - 1 };
        let mut out = Poly { c: poly.c, len: 0 };
        let mut add = |c: Corner| {
            out.c[out.len] = c;
            out.len += 1;
        };
        for k in 0..edges {
            let (a, b) = (&poly.c[k], &poly.c[(k + 1) % len]);
            let (da, db) = (d(a), d(b));
            if da >= 0.0 {
                add(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                add(a.towards(b, da / (da - db)));
            }
        }
        if !closed && d(&poly.c[len - 1]) >= 0.0 {
            add(poly.c[len - 1]);
        }
        poly = out;
    }
    poly
}

/// The sum of the builders' test of a triangle's side (`p`: its corners' places, 24.8,
/// shifted right by `shift`), exactly.
fn side_sum(p: [[i32; 2]; 3], shift: u32) -> i64 {
    let q = p.map(|c| c.map(|v| (v >> shift) as i64));
    (q[1][1] - q[0][1]) * (q[2][0] - q[1][0]) + (q[2][1] - q[1][1]) * (q[0][0] - q[1][0])
}

/// Whether the builder's 32-bit test of the triangle's side can overflow: each of its two
/// products under 2^30, their sum fits. In the original's 600 rows a rare large triangle, at
/// 2160 rows common: a face turned toward the camera was dropped (a rock's face missing), one
/// turned away drawn.
fn overflows(p: [[i32; 2]; 3], shift: u32) -> bool {
    let q = p.map(|c| c.map(|v| (v >> shift) as i64));
    let span = |j: usize| {
        (0..3)
            .map(|k| (q[k][j] - q[(k + 1) % 3][j]).abs())
            .max()
            .unwrap()
    };
    span(0) * span(1) >= 1 << 30
}

/// Whether a triangle with side sum `s` is drawn (turned toward the camera).
fn drawn(s: i64, mirrored: bool) -> bool {
    if mirrored { s < 0 } else { s > 0 }
}

/// The exact place in camera space of a still object's points (one not turned: the
/// transform's sums are linear in its vertices). The transforms keep only whole units of z
/// (the sum shifted right by 16), and the one for a focal length above 300 (0x44a3d0) stores
/// 4 * X / z, which overflows for a point at the eye's plane far off on its side: such a
/// corner lay anywhere, and a face with it covered the top of the picture for a picture (a dark
/// flicker at a bend, where the camera passes close by the rock).
struct Exact {
    /// the object's place less the camera's (unrounded)
    base: [f64; 3],
    /// the view's matrix: the rows for X, Y (24.8 pixels times z) and the depth (65536 a
    /// unit), each for x, y, z
    rows: [[f64; 3]; 3],
    /// X and Y as the points have them (the transform's sums times 4 or 1)
    scale: f64,
    near: f64,
}

impl Exact {
    /// Vertex `p` in camera space (as the transforms: x + base, base - y, z + base).
    fn at(&self, p: [i32; 3]) -> [f64; 3] {
        let d = [
            p[0] as f64 + self.base[0],
            self.base[1] - p[1] as f64,
            p[2] as f64 + self.base[2],
        ];
        let sum = |r: &[f64; 3]| d[0] * r[0] + d[1] * r[1] + d[2] * r[2];
        [
            self.scale * sum(&self.rows[0]),
            self.scale * sum(&self.rows[1]),
            self.near + sum(&self.rows[2]) / 65536.0,
        ]
    }
}

/// An object's faces and points, built anew.
struct Clipped {
    /// the index of the first new point: they lie in the ring, and the builders find a point
    /// at the object's points + 12 * its index (32 bits: any place 12 bytes apart is one)
    first: u32,
    /// the new points (x, y, z)
    points: Vec<[i32; 3]>,
    faces: Vec<u8>,
    count: u32,
}

impl Clipped {
    /// The corner's point: a new one projected as the transforms do (X / z, Y / z).
    fn point(&mut self, c: &Corner, v: &View) -> u32 {
        if let Some(p) = c.point {
            return p;
        }
        let [x, y] = c.place(v);
        self.points.push([x, y, c.z.round() as i32]);
        self.first.wrapping_add(self.points.len() as u32 - 1)
    }

    fn push(&mut self, face: &[u8]) {
        self.faces.extend_from_slice(face);
        self.count += 1;
    }

    /// Triangle `tri` as a face like `face`: dropped when turned away, halved (its longest
    /// edge, in camera space) while the builder's test can overflow.
    fn triangle(&mut self, face: &[u8], shape: Shape, tri: [Corner; 3], v: &View, depth: u32) {
        let p = tri.map(|c| c.place(v));
        let shift = shape.side_shift();
        if !drawn(side_sum(p, shift), v.mirrored) {
            return;
        }
        if overflows(p, shift) && depth < 16 {
            let len = |k: usize| {
                let (a, b) = (p[k], p[(k + 1) % 3]);
                let d = [a[0] - b[0], a[1] - b[1]].map(|d| d as f64);
                d[0] * d[0] + d[1] * d[1]
            };
            let k = (0..3).max_by(|&a, &b| len(a).total_cmp(&len(b))).unwrap();
            let (a, b, c) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
            let m = a.towards(&b, 0.5);
            self.triangle(face, shape, [a, m, c], v, depth + 1);
            self.triangle(face, shape, [m, b, c], v, depth + 1);
            return;
        }
        let mut f = [0u8; 0x2c];
        let f = &mut f[..face.len()];
        f.copy_from_slice(face);
        for (j, c) in tri.iter().enumerate() {
            let p = self.point(c, v);
            wr(f, 4 + 4 * j, p);
            if shape == Shape::Textured {
                wr(f, 0x10 + 8 * j, c.uv[0].round() as i32 as u32);
                wr(f, 0x14 + 8 * j, c.uv[1].round() as i32 as u32);
            }
        }
        self.push(f);
    }
}

fn rd(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn wr(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// The faces of an object (`mesh`, its points `pts`) the builders would draw wrongly, made
/// anew: those with a corner nearer than the camera's distance cut at the clip plane, those
/// whose test of their side can overflow cut at the guard rectangle and halved; None when it
/// has none.
fn clip_object(
    mesh: u32,
    pts: u32,
    first: u32,
    exact: Option<&Exact>,
    v: &View,
) -> Option<Clipped> {
    let m = mem();
    let n = m.rd32(mesh) as usize;
    // the buffer holds 20000 points (0x4468d0)
    if n == 0 || n > 20000 {
        return None;
    }
    let src: &[u8] = m.slice(pts, 12 * n);
    let point = |k: u32| -> Option<[i32; 3]> {
        let p = src.get(12 * k as usize..12 * k as usize + 12)?;
        Some(std::array::from_fn(|j| rd(p, 4 * j) as i32))
    };
    // no point nearer, and the whole object small enough for the test without a shift
    let (mut lo, mut hi, mut nearest) = ([i32::MAX; 2], [i32::MIN; 2], i32::MAX);
    for p in src.chunks_exact(12) {
        for j in 0..2 {
            lo[j] = lo[j].min(rd(p, 4 * j) as i32);
            hi[j] = hi[j].max(rd(p, 4 * j) as i32);
        }
        nearest = nearest.min(rd(p, 8) as i32);
    }
    let span = |j: usize| hi[j] as i64 - lo[j] as i64;
    if nearest >= v.near && span(0) * span(1) < 1 << 30 {
        return None;
    }
    let faces_at = mesh + 8 + 12 * n as u32;
    // made at the first face made anew: the faces before it copied as they are
    let mut out: Option<Clipped> = None;
    let count = m.rd32(mesh + 4);
    let mut at = faces_at;
    for done in 0..count {
        let t = m.rd8(at);
        let Some((size, shape)) = builder(t) else {
            // its builder ends the object's faces
            if let Some(out) = &mut out {
                out.push(m.slice(at, 4));
            }
            break;
        };
        let face: &[u8] = m.slice(at, size as usize);
        let before = at;
        at += size;
        let corners = match shape {
            Shape::Point => 1,
            Shape::Line => 2,
            Shape::Flat | Shape::Textured => 3,
        };
        let mut ps = [[0i32; 3]; 3];
        let mut idx = [0u32; 3];
        let mut known = true;
        for k in 0..corners {
            idx[k] = rd(face, 4 + 4 * k);
            match point(idx[k]) {
                Some(p) => ps[k] = p,
                None => known = false,
            }
        }
        let ps = &ps[..corners];
        let near = ps.iter().any(|p| p[2] < v.near);
        let triangle = matches!(shape, Shape::Flat | Shape::Textured);
        let large =
            triangle && overflows([0, 1, 2].map(|k| [ps[k][0], ps[k][1]]), shape.side_shift());
        let out = match &mut out {
            // as the game has it
            Some(out) if known && !near && !large => {
                out.push(face);
                continue;
            }
            None if known && !near && !large => continue,
            Some(out) => out,
            None => out.insert(Clipped {
                first,
                points: Vec::new(),
                faces: m.slice(faces_at, (before - faces_at) as usize).to_vec(),
                count: done,
            }),
        };
        // a face with a corner that is no point; sprites and dots are drawn only beyond a
        // depth of 200
        if !known || shape == Shape::Point {
            continue;
        }
        let textured = shape == Shape::Textured;
        let cs: [Corner; 3] = std::array::from_fn(|k| {
            let k = k.min(corners - 1);
            let (p, z) = (ps[k], ps[k][2] as f64);
            let uv = |o: usize| rd(face, o + 8 * k) as i32 as f64;
            // nearer than the camera: its exact depth, and projected anew with it (when the
            // whole units are within 1 of it: else as it is)
            let exact = exact
                .filter(|_| p[2] < v.near)
                .map(|e| {
                    let at = mesh + 8 + 12 * idx[k];
                    e.at(std::array::from_fn(|j| m.rd32(at + 4 * j as u32) as i32))
                })
                .filter(|e| (e[2] - z - 0.5).abs() <= 1.5);
            let [x, y, z] = exact.unwrap_or([
                (p[0] - v.centre[0]) as f64 * z,
                (p[1] - v.centre[1]) as f64 * z,
                z,
            ]);
            Corner {
                x,
                y,
                z,
                uv: if textured {
                    [uv(0x10), uv(0x14)]
                } else {
                    [0.0; 2]
                },
                point: if exact.is_some() { None } else { Some(idx[k]) },
            }
        });
        let poly = cut(&cs[..corners], triangle, v);
        let poly = poly.corners();
        if !triangle {
            if poly.len() == 2 {
                let mut f = [0u8; 0x18];
                let f = &mut f[..face.len()];
                f.copy_from_slice(face);
                for (k, c) in poly.iter().enumerate() {
                    let p = out.point(c, v);
                    wr(f, 4 + 4 * k, p);
                }
                out.push(f);
            }
            continue;
        }
        // a fan over the polygon
        for k in 1..poly.len().saturating_sub(1) {
            out.triangle(face, shape, [poly[0], poly[k], poly[k + 1]], v, 0);
        }
    }
    out
}

/// The largest face record.
const TAIL: u32 = 0x2c;

/// The ring's next free place.
static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(ARENA.0);

/// Where an object's new points (`pts`: its own) go: the ring's next place a whole number of
/// points from `pts`.
fn points_place(pts: u32) -> u32 {
    let at = NEXT.load(std::sync::atomic::Ordering::Relaxed);
    at + (12 - (at - pts) % 12) % 12
}

/// The visible objects (pointers, in the order of `OBJECTS`).
const VISIBLE: Us = Us(0x63c5cc);
/// The view's matrix (rows X, Y, depth; each for dx, dy, dz), set by the transforms.
const MATRIX: Us = Us(0x4cdc60);

/// The clip rectangle the builders test faces against (24.8: x0, y0, x1, y1).
const CLIP_RECT: Us = Us(0x49ca2c);
/// 0 or -1: the view mirrored.
const MIRRORED: Us = Us(0x49c9a8);

/// 0x44c1f0 with the faces the builders would draw wrongly made anew.
pub fn faces(c: &mut Cpu) {
    let m = mem();
    let view = m.rd32(VIEW.at());
    let table = m.rd32(OBJECTS.at());
    if view == 0 || table == 0 {
        return call_original(c, FACES.at());
    }
    let near = m.rd32(NEAR.at()) as i32;
    let centre = [m.rd32(CENTRE_X.at()) as i32, m.rd32(CENTRE_Y.at()) as i32];
    let rect = [0, 4, 8, 12].map(|o| m.rd32(CLIP_RECT.at() + o) as i32 as f64);
    let margin = MARGIN * 256.0;
    let v = View {
        near,
        zc: near as f64 / CLIP_PART,
        centre,
        guard: [
            rect[0] - margin - centre[0] as f64,
            rect[1] - margin - centre[1] as f64,
            rect[2] + margin - centre[0] as f64,
            rect[3] + margin - centre[1] as f64,
        ],
        mirrored: m.rd32(MIRRORED.at()) != 0,
    };
    let n = m.rd32(view + 0x60);
    let visible = m.rd32(VISIBLE.at());
    let rd64 = |a: u32| f64::from_bits(m.rd32(a) as u64 | (m.rd32(a + 4) as u64) << 32);
    let camera: [f64; 3] = std::array::from_fn(|j| rd64(view + 8 * j as u32));
    let rows: [[f64; 3]; 3] = std::array::from_fn(|r| {
        std::array::from_fn(|j| m.rd32(MATRIX.at() + 12 * r as u32 + 4 * j as u32) as i32 as f64)
    });
    // the transform for a focal length above 300 (0x44a3d0) stores 4 * X / z
    let scale = if m.rd32(view + 0x80) as i32 > 300 {
        4.0
    } else {
        1.0
    };
    let mut saved = Vec::new();
    let mut made = Vec::new();
    for k in 0..n {
        let e = table + 8 * k;
        let (mesh, pts) = (m.rd32(e), m.rd32(e + 4));
        if mesh == 0 || pts == 0 {
            continue;
        }
        // the object's points lie in the guest's heap, below the ring
        if pts >= ARENA.0 {
            continue;
        }
        // a still object (not turned): its points' exact depths
        let o = m.rd32(visible + 4 * k);
        let exact = (o != 0 && (0..3).all(|j| m.rd16(o + 0x18 + 2 * j) == 0)).then(|| Exact {
            base: std::array::from_fn(|j| m.rd32(o + 0xc + 4 * j as u32) as i32 as f64 - camera[j]),
            rows,
            scale,
            near: near as f64,
        });
        let mut start = points_place(pts);
        let Some(mut cl) = clip_object(mesh, pts, (start - pts) / 12, exact.as_ref(), &v) else {
            continue;
        };
        // the points, then the mesh: no vertices, the faces after the header, then a record's
        // room of zeros (a builder reads the next face's type before it counts the last one off)
        let size = |cl: &Clipped| 12 * cl.points.len() as u32 + 8 + cl.faces.len() as u32 + TAIL;
        if start + size(&cl) > ARENA.1 {
            NEXT.store(ARENA.0, std::sync::atomic::Ordering::Relaxed);
            start = points_place(pts);
            match clip_object(mesh, pts, (start - pts) / 12, exact.as_ref(), &v) {
                Some(again) => cl = again,
                None => continue,
            }
        }
        let to = m.slice(start, 12 * cl.points.len());
        for (pt, to) in cl.points.iter().zip(to.chunks_exact_mut(12)) {
            for (i, x) in pt.iter().enumerate() {
                wr(to, 4 * i, *x as u32);
            }
        }
        let ms = start + 12 * cl.points.len() as u32;
        let len = cl.faces.len();
        m.wr32(ms, 0);
        m.wr32(ms + 4, cl.count);
        m.slice(ms + 8, len).copy_from_slice(&cl.faces);
        m.slice(ms + 8 + len as u32, TAIL as usize).fill(0);
        NEXT.store(
            (start + size(&cl) + 3) & !3,
            std::sync::atomic::Ordering::Relaxed,
        );
        saved.push((e, mesh));
        m.wr32(e, ms);
        made.extend(cl.points.iter().map(|&p| (p, k)));
    }
    crate::gpu::points_added(&made);
    call_original(c, FACES.at());
    for (e, mesh) in saved {
        m.wr32(e, mesh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view of 1280 x 960 centred at the origin, near 40.
    fn view() -> View {
        let g = 704.0 * 256.0;
        View {
            near: 40,
            zc: 5.0,
            centre: [0, 0],
            guard: [-g, -544.0 * 256.0, g, 544.0 * 256.0],
            mirrored: false,
        }
    }

    fn corner(x: f64, y: f64, z: f64, u: f64) -> Corner {
        // X, Y as the transforms have them: pixels (24.8) times z
        Corner {
            x: x * 256.0 * z,
            y: y * 256.0 * z,
            z,
            uv: [u, 0.0],
            point: Some(0),
        }
    }

    #[test]
    fn a_corner_behind_the_plane_makes_four() {
        let tri = vec![
            corner(0.0, 0.0, 100.0, 0.0),
            corner(10.0, 0.0, 100.0, 256.0),
            corner(0.0, 10.0, -50.0, 512.0),
        ];
        let poly = cut(&tri, true, &view());
        let poly = poly.corners();
        assert_eq!(poly.len(), 4);
        assert!(poly.iter().all(|c| c.z >= 5.0 - 1e-9));
        let new: Vec<_> = poly.iter().filter(|c| c.point.is_none()).collect();
        assert_eq!(new.len(), 2);
        for c in new {
            assert!((c.z - 5.0).abs() < 1e-9);
            assert!(c.uv[0] > 0.0 && c.uv[0] < 512.0);
        }
    }

    #[test]
    fn far_off_corners_stop_at_the_guard() {
        let tri = vec![
            corner(0.0, 0.0, 10.0, 0.0),
            corner(1e6, 0.0, 10.0, 0.0),
            corner(0.0, 10.0, 10.0, 0.0),
        ];
        let poly = cut(&tri, true, &view());
        let poly = poly.corners();
        assert!(poly.iter().all(|c| c.x / c.z / 256.0 <= 704.0 + 1e-6));
    }

    #[test]
    fn a_face_in_front_stays_as_it_is() {
        let tri = vec![
            corner(0.0, 0.0, 100.0, 0.0),
            corner(10.0, 0.0, 100.0, 0.0),
            corner(0.0, 10.0, 90.0, 0.0),
        ];
        let poly = cut(&tri, true, &view());
        let poly = poly.corners();
        assert_eq!(poly.len(), 3);
        assert!(poly.iter().all(|c| c.point.is_some()));
    }

    #[test]
    fn a_line_is_cut_once() {
        let line = vec![corner(0.0, 0.0, 100.0, 0.0), corner(0.0, 0.0, -100.0, 0.0)];
        let poly = cut(&line, false, &view());
        let poly = poly.corners();
        assert_eq!(poly.len(), 2);
        assert!((poly[1].z - 5.0).abs() < 1e-9);
    }

    /// 1/256 pixels.
    fn px(p: [[i32; 2]; 3]) -> [[i32; 2]; 3] {
        p.map(|c| c.map(|v| v * 256))
    }

    #[test]
    fn the_test_overflows_for_large_triangles_only() {
        // drawn: (y1 - y0) (x2 - x1) + (y2 - y1) (x0 - x1) > 0
        let small = px([[0, 0], [0, 100], [100, 100]]);
        assert!(!overflows(small, 4) && !overflows(small, 0));
        assert!(drawn(side_sum(small, 4), false));
        // 1000 x 1000 pixels: too large without a shift, not with 4
        let mid = px([[0, 0], [0, 1000], [1000, 1000]]);
        assert!(overflows(mid, 0) && !overflows(mid, 4));
        let large = px([[0, 0], [0, 4000], [4000, 4000]]);
        assert!(overflows(large, 4));
        // what the builder's 32 bits make of it: turned away
        let q = large.map(|c| c.map(|v| v >> 4));
        let s32 = (q[1][1] - q[0][1])
            .wrapping_mul(q[2][0] - q[1][0])
            .wrapping_add((q[2][1] - q[1][1]).wrapping_mul(q[0][0] - q[1][0]));
        assert!(s32 <= 0 && side_sum(large, 4) > 0);
    }

    #[test]
    fn a_large_triangle_is_halved_until_the_test_holds() {
        let v = view();
        let mut out = Clipped {
            first: 0,
            points: vec![],
            faces: Vec::new(),
            count: 0,
        };
        let face = [0x0fu8; 0x14];
        let c = |x: f64, y: f64| Corner {
            x: x * 256.0 * 100.0,
            y: y * 256.0 * 100.0,
            z: 100.0,
            uv: [0.0; 2],
            point: None,
        };
        out.triangle(
            &face,
            Shape::Flat,
            [c(-600.0, -400.0), c(-600.0, 400.0), c(600.0, 400.0)],
            &v,
            0,
        );
        assert!(out.count > 1);
        for f in out.faces.chunks(0x14) {
            let p = [0, 1, 2].map(|j| {
                let q = out.points[rd(f, 4 + 4 * j) as usize];
                [q[0], q[1]]
            });
            assert!(!overflows(p, 0) && drawn(side_sum(p, 0), false));
        }
        // turned away: dropped
        let mut away = Clipped {
            first: 0,
            points: vec![],
            faces: Vec::new(),
            count: 0,
        };
        away.triangle(
            &face,
            Shape::Flat,
            [c(-600.0, -400.0), c(600.0, 400.0), c(-600.0, 400.0)],
            &v,
            0,
        );
        assert_eq!(away.count, 0);
    }
}
