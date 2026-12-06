//! A list of the game's primitives read into triangles for the GPU.

use recomp::ver::Us;
use std::collections::HashMap;
use std::sync::Mutex;
use win32::platform::mem;

/// The view being drawn: its points' count at +0x5c (see `pictures::OBJECTS_TO_VIEW`).
const VIEW: Us = Us(0x63c5f0);
/// The view's points: x, y (24.8, on the screen), z (the depth), 12 bytes each.
const POINTS: Us = Us(0x63c5ec);

/// The depth of each point projected since the last list, by its place on the screen. The
/// primitives copy their corners' places from these points (the faces' builders, 0x44bb90 and
/// others), so a corner finds its true depth here: affine triangles carry none, perspective
/// ones carry one the game pulls toward the face's mean between keys 480 and 720 (its fade to
/// affine), which made neighbouring faces fight.
///
/// Kept as each pass projects them (`points_made`): a frame projects the cars and the world
/// in passes of their own into the same buffer, and with what was left at the list the car
/// had no depth (what came after it was drawn over it).
///
/// With each point its object (`Seen`): the game draws an object's faces in its order (a
/// wheel's rim after its tread, though the rim lies a little inside), which the depth alone
/// lost (`render::SAME_OBJECT`).
static SEEN: Mutex<Option<HashMap<(i32, i32), Seen>>> = Mutex::new(None);

/// A point's depth and object (numbered anew for each pass's objects).
#[derive(Clone, Copy)]
pub struct Seen {
    pub z: i32,
    pub object: u32,
}

/// A point of no object.
const NONE: u32 = u32::MAX;

/// The visible objects' table (mesh, points; 8 bytes each, [view +0x60] of them).
const OBJECTS: Us = Us(0x63c5fc);
/// The number of the last pass's first object; the next pass's.
static PASS: Mutex<(u32, u32)> = Mutex::new((0, 0));

/// A pass's points (0x449e70 has just run).
pub fn points_made() {
    let m = mem();
    let view = m.rd32(VIEW.at());
    let pts = m.rd32(POINTS.at());
    if view == 0 || pts == 0 {
        return;
    }
    // the buffer holds 20000 points (0x4468d0)
    let n = m.rd32(view + 0x5c).min(20000);
    // each object's points: from its entry's place on (sorted by place)
    let table = m.rd32(OBJECTS.at());
    let count = if table == 0 { 0 } else { m.rd32(view + 0x60) };
    let mut starts: Vec<(u32, u32)> = (0..count).map(|k| (m.rd32(table + 8 * k + 4), k)).collect();
    starts.sort_unstable();
    let base = {
        let mut p = PASS.lock().unwrap();
        *p = (p.1, p.1.wrapping_add(count));
        p.0
    };
    let mut seen = SEEN.lock().unwrap();
    let at = seen.get_or_insert_with(HashMap::new);
    // lists not drawn by us (a menu's) leave theirs: not without end
    if at.len() > 200_000 {
        at.clear();
    }
    for k in 0..n {
        let a = pts + 12 * k;
        let z = m.rd32(a + 8) as i32;
        if z > 0 {
            let i = starts.partition_point(|s| s.0 <= a);
            // none: a point before every object's (not seen)
            let object = if i > 0 { base.wrapping_add(starts[i - 1].1) } else { NONE };
            at.insert((m.rd32(a) as i32, m.rd32(a + 4) as i32), Seen { z, object });
        }
    }
}

/// Points made by the clipping near the camera (`clip.rs`): x, y, z and the object's entry
/// in the last pass's table.
pub fn points_added(points: &[([i32; 3], u32)]) {
    let base = PASS.lock().unwrap().0;
    let mut seen = SEEN.lock().unwrap();
    let at = seen.get_or_insert_with(HashMap::new);
    for (p, k) in points {
        at.insert((p[0], p[1]), Seen { z: p[2], object: base.wrapping_add(*k) });
    }
}

/// The points seen since the last list (taken: the next list starts anew).
fn depths() -> HashMap<(i32, i32), Seen> {
    SEEN.lock().unwrap().take().unwrap_or_default()
}

/// A corner's place as the game has it (24.8).
fn key(v: &Vertex) -> (i32, i32) {
    ((v.x * 256.0).round() as i32, (v.y * 256.0).round() as i32)
}

/// The triangle's corners at their points' depths. A corner without a point (a few far
/// triangles have one) takes the mean of those with one; with none, a perspective or flat
/// triangle keeps its own depths and the rest stays without (drawn in the list's order).
/// Corners near the camera have their true depth too: the faces are cut at a plane close to
/// the eye (`clip.rs`; before, the game put such a corner at its nearest depth, and the ground
/// under the car hid the car).
fn true_depths(tri: &mut Tri, at: &HashMap<(i32, i32), Seen>) {
    let found = tri.v.map(|v| at.get(&key(&v)).copied());
    // its object only when its corners agree (a point of another object at the same place
    // would put it at that object's depth)
    let objects: Vec<u32> = found.iter().flatten().map(|s| s.object).collect();
    tri.object = (objects.len() >= 2 && objects.iter().all(|&o| o == objects[0] && o != NONE))
        .then(|| objects[0]);
    let found = found.map(|s| s.map(|s| s.z));
    let known: Vec<i32> = found.iter().flatten().copied().collect();
    if known.is_empty() {
        return;
    }
    let mean = known.iter().map(|&z| z as f32).sum::<f32>() / known.len() as f32;
    for (v, z) in tri.v.iter_mut().zip(found) {
        v.z = z.map_or(mean, |z| z as f32);
    }
}

/// Every textured triangle with its corners' true depths drawn perspective-correct (w = z).
/// The game draws only some so (0x44bb90: faces with a key up to 720 and of some materials;
/// between keys 480 and 720 with their z pulled toward the mean), all others affine: their
/// textures slid over the faces as the camera moved. Before `flat_objects`, which gives small
/// objects one depth for the depth test only.
fn perspective(tri: &mut Tri) {
    if matches!(tri.kind, 0x11 | 0x12 | 0x14 | 0x15) && tri.has_depth() {
        tri.v.iter_mut().for_each(|v| v.w = v.z);
    }
}

/// One corner: place in pixels, texture place in texels and w (the depth for textures that
/// have one, see `perspective`; else 1), the texture page's layer (or -1), a flat
/// colour (or -1), the blend table's layer (or -1), the depth for the depth test (0: the
/// primitive has none) and the bias that lets later primitives win at the same depth, a
/// sprite's rectangle. Layers, bias and slot are set when the triangles are drawn.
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
    pub z: f32,
    pub bias: f32,
    /// a sprite's texels in its page (u0, v0, u1, v1; empty for other primitives): filtering
    /// reads none outside it
    pub rect: [f32; 4],
    /// the texture baked through its blend table (`blend.rs`): its slot, set when drawn
    pub baked: f32,
    /// the primitive's clip rectangle (x0, y0, x1, y1 inclusive pixels): nothing outside it
    pub clip: [f32; 4],
    /// 1: a picture of the HUD (in colours unfiltered, as the game draws it)
    pub hud: f32,
}

/// A triangle and the pages it reads (guest addresses of the texture and the blend table, 0
/// for none).
pub struct Tri {
    /// the primitive's type
    pub kind: u32,
    pub v: [Vertex; 3],
    pub page: u32,
    pub table: u32,
    /// the object its corners' points belong to, when found
    pub object: Option<u32>,
}

impl Tri {
    /// Whether all its corners have a depth (almost all: see `true_depths`): such triangles
    /// are drawn with the depth test, the others in the list's order over whatever is there.
    pub fn has_depth(&self) -> bool {
        self.v.iter().all(|v| v.z > 0.0)
    }

    /// How it meets the depth: not at all (no depth), tested only (flat blended triangles:
    /// the cars' shadows and tyre marks, flat objects of their own just over or under the
    /// ground: tested they vanished into it, so they count a little nearer and write none),
    /// or tested and written.
    pub fn depth(&self) -> Depth {
        if !self.has_depth() {
            Depth::None
        } else if self.kind == 0x13 {
            Depth::Test
        } else {
            Depth::Write
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    None,
    Test,
    Write,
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
    tris.push(Tri { kind, v: [a, b, c], page: 0, table, object: None });
    tris.push(Tri { kind, v: [b, c, d], page: 0, table, object: None });
}

impl Scene {
    /// The list's primitives (`list`: the pointers), in its clip rectangle; `shades` the list's
    /// colour table (header +0xc, the background's colour is in it).
    pub fn read(list: u32, clip: [i32; 4], shades: u32) -> Scene {
        Scene::read_as(list, clip, shades, true)
    }

    /// A list drawn over the picture (the HUD's): no depth, pictures unfiltered.
    pub fn read_flat(list: u32, clip: [i32; 4], shades: u32) -> Scene {
        Scene::read_as(list, clip, shades, false)
    }

    fn read_as(list: u32, clip: [i32; 4], shades: u32, world: bool) -> Scene {
        let m = mem();
        let at = if world { depths() } else { HashMap::new() };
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
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: w(8), table, object: None });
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
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: 0, table: w(8), object: None });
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
                            z: z.max(0) as f32,
                            color: -1.0,
                            ..Default::default()
                        }
                    };
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: w(1), table, object: None });
                }
                // flat triangle: x, y, z x3, a colour
                0x0f => {
                    let color = (w(10) & 0xff) as f32;
                    let corner = |k: u32| Vertex {
                        x: fx(w(1 + 3 * k)),
                        y: fx(w(2 + 3 * k)),
                        w: 1.0,
                        z: (w(3 + 3 * k) as i32).max(0) as f32,
                        color,
                        ..Default::default()
                    };
                    tris.push(Tri { kind: t, v: [0, 1, 2].map(corner), page: 0, table: 0, object: None });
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
                    let from = tris.len();
                    rect(&mut tris, t, [x, y, x + 1.0, y + 1.0], w(3) & 0xff, w(4));
                    if let Some(&Seen { z, .. }) = at.get(&(w(1) as i32, w(2) as i32)) {
                        for tri in &mut tris[from..] {
                            tri.v.iter_mut().for_each(|v| v.z = z as f32);
                        }
                    }
                }
                // a sprite: its record (anchor x, y; u0, v0, u1, v1 (8.8); the texture page;
                // the blend table), a 2x2 matrix (16.16: a, b, c, d), its place (24.8). The
                // corners: place - anchor through the matrix, then the width along (a, b) and
                // the height along (c, d); drawn as two blended triangles (0x455648).
                0x07 => {
                    let mx = w(2);
                    let matrix = [0, 1, 2, 3].map(|k| m.rd32(mx + 4 * k));
                    // the depth of the point it stands at, all over (it faces the camera)
                    let z = at.get(&(w(3) as i32, w(4) as i32)).map_or(0.0, |s| s.z as f32);
                    let mut two = sprite(w(1), matrix, w(3), w(4));
                    two.iter_mut().flat_map(|t| t.v.iter_mut()).for_each(|v| v.z = z);
                    tris.extend(two);
                }
                _ => missing(t),
            }
        }
        if world {
            for tri in &mut tris {
                if !matches!(tri.kind, 0x00 | 0x02 | 0x07) {
                    true_depths(tri, &at);
                    perspective(tri);
                }
            }
            flat_objects(&mut tris);
        }
        let c = clip.map(|v| v as f32);
        for v in tris.iter_mut().flat_map(|t| t.v.iter_mut()) {
            v.clip = c;
            if !world {
                v.z = 0.0;
                v.hud = 1.0;
            }
        }
        Scene { tris, clip }
    }
}

/// A rectangle (x0, y0, x1, y1: pixels' edges) of one colour, without depth.
pub fn fill(r: [f32; 4], color: u32) -> Vec<Tri> {
    let mut tris = Vec::new();
    rect(&mut tris, 0, r, color, 0);
    tris
}

/// A sprite: its record (`r`: anchor x, y; u0, v0, u1, v1 (8.8); the texture page; the blend
/// table), a 2x2 matrix (16.16: a, b, c, d), its place x, y (24.8). The corners: place - anchor
/// through the matrix, then the width along (a, b) and the height along (c, d); drawn as two
/// blended triangles (0x455648), without depth.
pub fn sprite(r: u32, [a, b, c, d]: [u32; 4], x: u32, y: u32) -> [Tri; 2] {
    let m = mem();
    let rec = |k: u32| m.rd32(r + 4 * k);
    let (ax, ay) = (rec(0).wrapping_neg(), rec(1).wrapping_neg());
    let (u0, v0, u1, v1) = (rec(2), rec(3), rec(4), rec(5));
    let (wd, ht) = (u1.wrapping_sub(u0), v1.wrapping_sub(v0));
    let p0x = mul(ax, a) + mul(ay, c) + x as i32;
    let p0y = mul(ax, b) + mul(ay, d) + y as i32;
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
    let (u0, v0, u1, v1) = (fx(u0), fx(v0), fx(u1), fx(v1));
    let rect = [u0.min(u1), v0.min(v1), u0.max(u1), v0.max(v1)];
    let [pa, pb, pc, pd] = [pa, pb, pc, pd].map(|v| Vertex { rect, ..v });
    [
        Tri { kind: 7, v: [pa, pb, pc], page, table, object: None },
        Tri { kind: 7, v: [pb, pc, pd], page, table, object: None },
    ]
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

/// How deep (relative to its nearest point) an object may be and still be drawn at one depth.
const FLAT_OBJECT: f32 = 1.25;

/// Small objects (a wheel, a car's body, a sign) at one depth, their nearest: their faces in
/// the game's order among themselves (a wheel's rim drawn after its tread, though it lies a
/// little inside: with the true depths the tread hid most of it, and its turning), the depth
/// between them and the rest. Large ones (the ground, walls) keep their true depths.
fn flat_objects(tris: &mut [Tri]) {
    let mut range: HashMap<u32, (f32, f32)> = HashMap::new();
    for tri in tris.iter().filter(|t| t.has_depth()) {
        if let Some(o) = tri.object {
            let r = range.entry(o).or_insert((f32::MAX, 0.0));
            for v in &tri.v {
                *r = (r.0.min(v.z), r.1.max(v.z));
            }
        }
    }
    for tri in tris.iter_mut().filter(|t| t.has_depth()) {
        let Some(&(near, far)) = tri.object.and_then(|o| range.get(&o)) else {
            continue;
        };
        if far <= near * FLAT_OBJECT {
            tri.v.iter_mut().for_each(|v| v.z = near);
        }
    }
}
