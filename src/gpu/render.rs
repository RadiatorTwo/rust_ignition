//! The GPU's drawing of a list: palette indices into an R8 target of the screen's size.

use super::scene::{Depth, Scene, Vertex};
use glow::HasContext;
use std::collections::HashMap;
use win32::platform::gl::{compile, has_texture_barrier, texture_barrier, uniform};
use win32::platform::mem;

const VS: &str = r#"
layout(location = 0) in vec2 pos;
layout(location = 1) in vec3 uvw;
layout(location = 2) in vec3 kind;
layout(location = 3) in vec2 zb;
uniform vec2 size;
uniform vec2 shift;
out vec2 uv;
flat out vec3 k;
// 1 / depth, linear on the screen (0: none); the bias
noperspective out float iz;
flat out float bias;
void main() {
    // GL's row k is the screen's row k: read back as the frame buffer has it
    vec2 n = (pos + shift) / size * 2.0 - 1.0;
    // w: perspective-correct texture places (the depth; 1 for affine ones)
    gl_Position = vec4(n * uvw.z, 0.0, uvw.z);
    uv = uvw.xy;
    k = kind;
    iz = zb.x > 0.0 ? 1.0 / zb.x : 0.0;
    bias = zb.y;
}
"#;

const FS: &str = r#"
uniform sampler2DArray pages;
uniform sampler2D dst;
in vec2 uv;
flat in vec3 k;
noperspective in float iz;
flat in float bias;
out vec4 o;
int page(int layer, int x, int y) {
    return int(texelFetch(pages, ivec3(x & 255, y & 255, layer), 0).r * 255.0 + 0.5);
}
void main() {
    // k: the texture's layer, a flat colour (or -1), the blend table's layer (or -1)
    int s = k.y >= 0.0 ? int(k.y) : page(int(k.x), int(floor(uv.x)), int(floor(uv.y)));
    if (k.z >= 0.0) {
        int d = int(texelFetch(dst, ivec2(gl_FragCoord.xy), 0).r * 255.0 + 0.5);
        s = page(int(k.z), d, s);
        // left as it was (a transparent texel): no depth either, or it would hide what is
        // drawn behind it later
        if (s == d) discard;
    }
    o = vec4(float(s) / 255.0, 0.0, 0.0, 1.0);
    // the depth on a log scale (the game's depths stay below 2^17), less the bias
    gl_FragDepth = iz > 0.0 ? clamp(log2(1.0 / iz) / 17.0 - bias, 0.0, 1.0) : gl_FragCoord.z;
}
"#;

/// The geometry moved by half a pixel up and left: the game's renderer takes a pixel's
/// texture place at its corner, GL at its middle (compared with `RUSTIGNITION_GPU_CHECK`: 11%
/// of the pixels differed, 3% this way, the rest mostly the perspective the game makes linear
/// over 16 pixels).
pub const SHIFT: (f32, f32) = (-0.5, -0.5);

/// How much nearer (relative) than what is drawn a primitive may be and still lose to a later
/// one, over the whole list: the bias grows with the list's order up to it. Coplanar
/// primitives keep the game's order, real occlusions (a tree before the ground: 8%) do not.
const SAME_DEPTH: f32 = 1.01;

/// How much nearer (relative) primitives that are only tested count (`Depth::Test`).
const TEST_NEARER: f32 = 1.005;

/// The game's 64 KB pages (textures, blend tables) as layers of a texture array, each
/// uploaded again when its bytes changed.
struct Pages {
    tex: glow::Texture,
    /// page address -> layer, the bytes uploaded, the list they were last compared in
    layers: HashMap<u32, (u32, Box<[u8]>, u32)>,
    /// the list being drawn (`next_list`)
    list: u32,
    /// layer -> page address
    owners: Vec<u32>,
    next: u32,
}

const PAGE: usize = 0x1_0000;
const LAYERS: u32 = 256;

impl Pages {
    fn new(gl: &glow::Context) -> Pages {
        unsafe {
            let tex = gl.create_texture().expect("GL texture");
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(tex));
            for p in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, p, glow::NEAREST as i32);
            }
            gl.tex_image_3d(
                glow::TEXTURE_2D_ARRAY,
                0,
                glow::R8 as i32,
                256,
                256,
                LAYERS as i32,
                0,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            Pages {
                tex,
                layers: HashMap::new(),
                list: 0,
                owners: vec![0; LAYERS as usize],
                next: 0,
            }
        }
    }

    /// The page at `a` (64 KB aligned) as a layer, uploaded if new or changed.
    /// A list starts: each page is compared again (once in it).
    fn next_list(&mut self) {
        self.list = self.list.wrapping_add(1);
    }

    fn layer(&mut self, gl: &glow::Context, a: u32) -> u32 {
        let bytes = mem().slice(a, PAGE);
        if let Some((l, old, seen)) = self.layers.get_mut(&a) {
            if *seen != self.list {
                *seen = self.list;
                if **old != *bytes {
                    old.copy_from_slice(bytes);
                    upload(gl, self.tex, *l, bytes);
                }
            }
            return *l;
        }
        // a new page: the next layer, its page before forgotten
        let l = self.next;
        self.next = (self.next + 1) % LAYERS;
        let before = std::mem::replace(&mut self.owners[l as usize], a);
        if before != 0 {
            self.layers.remove(&before);
        }
        self.layers.insert(a, (l, bytes.to_vec().into_boxed_slice(), self.list));
        upload(gl, self.tex, l, bytes);
        l
    }
}

fn upload(gl: &glow::Context, tex: glow::Texture, layer: u32, bytes: &[u8]) {
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(tex));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_sub_image_3d(
            glow::TEXTURE_2D_ARRAY,
            0,
            0,
            0,
            layer as i32,
            256,
            256,
            1,
            glow::RED,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(bytes)),
        );
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
    }
}

/// An R8 texture of w x h with nearest filtering.
fn r8(gl: &glow::Context, w: u32, h: u32) -> glow::Texture {
    unsafe {
        let t = gl.create_texture().expect("GL texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        for p in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, p, glow::NEAREST as i32);
        }
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::R8 as i32,
            w as i32,
            h as i32,
            0,
            glow::RED,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        t
    }
}

/// The picture drawn (indices, the screen's first row in GL's first), its framebuffer, its
/// depth, and a copy of it that blending primitives read.
struct Target {
    tex: glow::Texture,
    fbo: glow::Framebuffer,
    depth: glow::Renderbuffer,
    dst: glow::Texture,
    size: (u32, u32),
}

pub struct Renderer {
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    pages: Pages,
    target: Option<Target>,
    verts: Vec<Vertex>,
    /// the geometry moved by this many pixels (x, y)
    shift: (f32, f32),
    /// blending primitives read the picture itself after a texture barrier, not a copy of it
    barrier: bool,
}

impl Renderer {
    pub fn new(gl: &glow::Context) -> Renderer {
        unsafe {
            let prog = compile(gl, VS, FS);
            let vao = gl.create_vertex_array().expect("GL vertex array");
            let vbo = gl.create_buffer().expect("GL buffer");
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let stride = size_of::<Vertex>() as i32;
            for (i, n, at) in [(0, 2, 0), (1, 3, 8), (2, 3, 20), (3, 2, 32)] {
                gl.enable_vertex_attrib_array(i);
                gl.vertex_attrib_pointer_f32(i, n, glow::FLOAT, false, stride, at);
            }
            gl.bind_vertex_array(None);
            Renderer {
                prog,
                vao,
                vbo,
                pages: Pages::new(gl),
                target: None,
                verts: Vec::new(),
                shift: SHIFT,
                barrier: has_texture_barrier(),
            }
        }
    }

    /// Draw `scene` into the target of w x h (made anew at another size) and read its clip
    /// rectangle back into `frame` (the frame buffer: rows `pitch` bytes apart, from its first).
    pub fn draw(
        &mut self,
        gl: &glow::Context,
        scene: &Scene,
        w: u32,
        h: u32,
        frame: &mut [u8],
        pitch: u32,
    ) -> bool {
        let [x0, y0, x1, y1] = scene.clip;
        let (x0, y0) = (x0.max(0), y0.max(0));
        let (x1, y1) = (x1.min(w as i32 - 1), y1.min(h as i32 - 1));
        let (sw, sh) = (x1 - x0 + 1, y1 - y0 + 1);
        if sw <= 0 || sh <= 0 || frame.len() < ((y1 as u32) * pitch + x1 as u32 + 1) as usize {
            return false;
        }
        unsafe {
            if self.target.as_ref().is_none_or(|t| t.size != (w, h)) {
                if let Some(t) = self.target.take() {
                    gl.delete_texture(t.tex);
                    gl.delete_texture(t.dst);
                    gl.delete_framebuffer(t.fbo);
                    gl.delete_renderbuffer(t.depth);
                }
                let tex = r8(gl, w, h);
                let fbo = gl.create_framebuffer().expect("GL framebuffer");
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(tex),
                    0,
                );
                let depth = gl.create_renderbuffer().expect("GL renderbuffer");
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
                gl.renderbuffer_storage(
                    glow::RENDERBUFFER,
                    glow::DEPTH_COMPONENT32F,
                    w as i32,
                    h as i32,
                );
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::RENDERBUFFER,
                    Some(depth),
                );
                // cleared once: as the game's frame buffer, the picture keeps what the last
                // one drew where nothing is drawn (holes in a track's geometry show what was
                // there, not black)
                gl.clear_color(0.0, 0.0, 0.0, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                self.target = Some(Target {
                    tex,
                    fbo,
                    depth,
                    dst: r8(gl, w, h),
                    size: (w, h),
                });
            }
            let t = self.target.as_ref().unwrap();
            // the corners with their pages' layers
            self.pages.next_list();
            self.verts.clear();
            let step = SAME_DEPTH.log2() / 17.0 / scene.tris.len().max(1) as f32;
            for (n, tri) in scene.tris.iter().enumerate() {
                let page = if tri.page != 0 { self.pages.layer(gl, tri.page) as f32 } else { 0.0 };
                let table = if tri.table != 0 {
                    self.pages.layer(gl, tri.table) as f32
                } else {
                    -1.0
                };
                for mut v in tri.v {
                    v.page = page;
                    v.table = table;
                    v.bias = n as f32 * step;
                    if tri.depth() == Depth::Test {
                        v.bias += TEST_NEARER.log2() / 17.0;
                    }
                    self.verts.push(v);
                }
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
            gl.viewport(0, 0, w as i32, h as i32);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x0, y0, sw, sh);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
            gl.color_mask(true, true, true, true);
            // the depth anew for each list (the picture is kept, see above)
            gl.depth_mask(true);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.depth_func(glow::LEQUAL);
            gl.use_program(Some(self.prog));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            let bytes = std::slice::from_raw_parts(
                self.verts.as_ptr() as *const u8,
                self.verts.len() * size_of::<Vertex>(),
            );
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STREAM_DRAW);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(if self.barrier { t.tex } else { t.dst }));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.pages.tex));
            gl.uniform_1_i32(uniform(gl, self.prog, "pages").as_ref(), 0);
            gl.uniform_1_i32(uniform(gl, self.prog, "dst").as_ref(), 1);
            gl.uniform_2_f32(uniform(gl, self.prog, "size").as_ref(), w as f32, h as f32);
            gl.uniform_2_f32(uniform(gl, self.prog, "shift").as_ref(), self.shift.0, self.shift.1);
            // batches in one draw each: a blending triangle reads the picture as it was at its
            // batch's start (after a texture barrier, else a copy of it), so it starts a new
            // batch where it overlaps one before it in the batch (GL keeps the order of a
            // draw's triangles, but a draw's own writes are not readable in it)
            let barrier = self.barrier;
            let bbox = |t: &super::scene::Tri| {
                let (xs, ys) = (t.v.map(|v| v.x), t.v.map(|v| v.y));
                [
                    xs.into_iter().fold(f32::MAX, f32::min),
                    ys.into_iter().fold(f32::MAX, f32::min),
                    xs.into_iter().fold(f32::MIN, f32::max),
                    ys.into_iter().fold(f32::MIN, f32::max),
                ]
            };
            let overlap = |a: &[f32; 4], b: &[f32; 4]| {
                a[0] <= b[2] + 1.0 && b[0] <= a[2] + 1.0 && a[1] <= b[3] + 1.0 && b[1] <= a[3] + 1.0
            };
            // `reads`: the union of the batch's blending triangles' bounds (empty: none)
            // `depth`: how the batch's triangles meet the depth
            let flush = |from: usize, to: usize, reads: [f32; 4], depth: Depth| {
                if to <= from {
                    return;
                }
                if depth == Depth::None {
                    gl.disable(glow::DEPTH_TEST);
                } else {
                    gl.enable(glow::DEPTH_TEST);
                    gl.depth_mask(depth == Depth::Write);
                }
                let rx0 = (reads[0].floor() as i32 - 1).max(x0);
                let ry0 = (reads[1].floor() as i32 - 1).max(y0);
                let rx1 = (reads[2].ceil() as i32 + 1).min(x0 + sw);
                let ry1 = (reads[3].ceil() as i32 + 1).min(y0 + sh);
                if rx1 > rx0 && ry1 > ry0 && barrier {
                    texture_barrier();
                } else if rx1 > rx0 && ry1 > ry0 {
                    gl.active_texture(glow::TEXTURE1);
                    gl.copy_tex_sub_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        rx0,
                        ry0,
                        rx0,
                        ry0,
                        rx1 - rx0,
                        ry1 - ry0,
                    );
                    gl.active_texture(glow::TEXTURE0);
                }
                gl.draw_arrays(glow::TRIANGLES, 3 * from as i32, 3 * (to - from) as i32);
            };
            const NONE: [f32; 4] = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            let union = |a: [f32; 4], b: [f32; 4]| {
                [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
            };
            let mut boxes: Vec<[f32; 4]> = Vec::new();
            let (mut start, mut reads) = (0, NONE);
            let mut depth = scene.tris.first().map_or(Depth::None, |t| t.depth());
            for (k, tri) in scene.tris.iter().enumerate() {
                let b = bbox(tri);
                // a batch is drawn with the depth test or without
                if tri.depth() != depth {
                    flush(start, k, reads, depth);
                    (start, reads) = (k, NONE);
                    boxes.clear();
                    depth = tri.depth();
                }
                if tri.table != 0 {
                    if boxes.iter().any(|o| overlap(o, &b)) {
                        flush(start, k, reads, depth);
                        (start, reads) = (k, NONE);
                        boxes.clear();
                    }
                    reads = union(reads, b);
                }
                boxes.push(b);
            }
            flush(start, scene.tris.len(), reads, depth);
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(true);
            // the picture into the frame buffer, row for row as it has them
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.pixel_store_i32(glow::PACK_ROW_LENGTH, pitch as i32);
            let at = (y0 as u32 * pitch + x0 as u32) as usize;
            gl.read_pixels(
                x0,
                y0,
                sw,
                sh,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut frame[at..])),
            );
            gl.pixel_store_i32(glow::PACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        true
    }
}
