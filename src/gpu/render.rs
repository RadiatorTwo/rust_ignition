//! The GPU's drawing of a list: palette indices into an R8 target of the screen's size.
//!
//! With an effect on (`effects.rs`: anti-aliasing, texture filtering) each batch is drawn into
//! a picture of colours as well, first (it reads the indices as they were at the batch's
//! start, as the batch's drawing of indices does), then into the indices. The colours are
//! shown where the frame still has these indices after the HUD (`window::set_layer`).

use super::blend::Blends;
use super::scene::{Depth, Scene, Tri, Vertex};
use glow::HasContext;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use win32::platform::gl::{Layer, compile, has_texture_barrier, texture_barrier, uniform};
use win32::platform::{mem, window};

const VS: &str = r#"
layout(location = 0) in vec2 pos;
layout(location = 1) in vec3 uvw;
layout(location = 2) in vec3 kind;
layout(location = 3) in vec2 zb;
layout(location = 4) in vec4 rect;
layout(location = 5) in float baked;
layout(location = 6) in vec4 clip;
layout(location = 7) in float hud;
uniform vec2 size;
uniform vec2 shift;
out vec2 uv;
flat out vec3 k;
// 1 / depth, linear on the screen (0: none); the bias
noperspective out float iz;
flat out float bias;
flat out vec4 r;
flat out float slot;
flat out vec4 cl;
flat out float flat2d;
void main() {
    // GL's row k is the screen's row k: read back as the frame buffer has it
    vec2 n = (pos + shift) / size * 2.0 - 1.0;
    // w: perspective-correct texture places (the depth; 1 for affine ones)
    gl_Position = vec4(n * uvw.z, 0.0, uvw.z);
    uv = uvw.xy;
    k = kind;
    iz = zb.x > 0.0 ? 1.0 / zb.x : 0.0;
    bias = zb.y;
    r = rect;
    slot = baked;
    cl = clip;
    flat2d = hud;
}
"#;

const FS: &str = r#"
uniform sampler2DArray pages;
uniform sampler2D dst;
in vec2 uv;
flat in vec3 k;
noperspective in float iz;
flat in float bias;
flat in vec4 cl;
flat in vec4 r;
out vec4 o;
int page(int layer, int x, int y) {
    return int(texelFetch(pages, ivec3(x & 255, y & 255, layer), 0).r * 255.0 + 0.5);
}
// the texel at uv, a sprite's (r: its rectangle) inside it (at its edges the next picture in
// the page showed, a line along the HUD's scaled pictures)
ivec2 texel() {
    vec2 t = r.z > r.x ? clamp(uv, r.xy, r.zw - 1.0 / 64.0) : uv;
    return ivec2(floor(t));
}
void main() {
    // the primitive's clip rectangle (x0, y0, x1, y1 inclusive)
    vec2 f = gl_FragCoord.xy;
    if (f.x < cl.x || f.y < cl.y || f.x > cl.z + 1.0 || f.y > cl.w + 1.0) discard;
    // k: the texture's layer, a flat colour (or -1), the blend table's layer (or -1)
    ivec2 at = texel();
    int s = k.y >= 0.0 ? int(k.y) : page(int(k.x), at.x, at.y);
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

/// The colours of a batch (`Colors`): what `FS` draws as indices, in colours, drawn with
/// dual-source blending (ONE, SRC1_COLOR: `o` added to the destination times `m`). Opaque
/// primitives: their colour, nothing kept. Through a blend table: its fit (`blend.rs`), baked
/// into the texture or, for flat ones, of their colour (`fits`: add in row 2 l, mul in 2 l + 1
/// of the table's layer l).
const FS_COLOR: &str = r#"
uniform sampler2DArray pages;
uniform sampler2DArray colors;
uniform sampler2DArray baked;
uniform sampler2D fits;
uniform sampler2D pal;
// the indices drawn (as `FS` reads them)
uniform sampler2D dst;
// 0: the nearest texel, as the game; else filtered
uniform int filtered;
in vec2 uv;
flat in vec3 k;
noperspective in float iz;
flat in float bias;
flat in vec4 r;
flat in float slot;
flat in vec4 cl;
// 1: a picture of the HUD (the nearest texel, as the game, also with filtering on)
flat in float flat2d;
layout(location = 0, index = 0) out vec4 o;
layout(location = 0, index = 1) out vec4 m;
int page(int layer, int x, int y) {
    return int(texelFetch(pages, ivec3(x & 255, y & 255, layer), 0).r * 255.0 + 0.5);
}
// palette entries are 0RGB words: their bytes are B G R 0
vec3 rgb(int i) {
    return texelFetch(pal, ivec2(i, 0), 0).bgr;
}
// a texel of an array in colours: the nearest, or filtered; a sprite's (r: its rectangle) at
// a level chosen here, at least `least`, and kept inside its rectangle, so neither its level
// nor the bilinear reads the page's other pictures around it
int filt;
ivec2 texel() {
    vec2 t = r.z > r.x ? clamp(uv, r.xy, r.zw - 1.0 / 64.0) : uv;
    return ivec2(floor(t));
}
vec4 tex(sampler2DArray t, float layer, float least) {
    if (filt == 0) return texelFetch(t, ivec3(texel() & 255, int(layer)), 0);
    if (r.z <= r.x) return texture(t, vec3(uv / 256.0, layer));
    vec2 dx = dFdx(uv), dy = dFdy(uv);
    float lod = max(0.5 * log2(max(dot(dx, dx), dot(dy, dy))), least);
    lod = min(lod, max(log2(min(r.z - r.x, r.w - r.y)) - 1.0, 0.0));
    float h = 0.5 * exp2(ceil(lod));
    vec2 mid = (r.xy + r.zw) * 0.5;
    vec2 c = clamp(uv, min(r.xy + h, mid), max(r.zw - h, mid));
    return textureLod(t, vec3(c / 256.0, layer), lod);
}
void main() {
    vec2 f = gl_FragCoord.xy;
    if (f.x < cl.x || f.y < cl.y || f.x > cl.z + 1.0 || f.y > cl.w + 1.0) discard;
    filt = flat2d > 0.5 ? 0 : filtered;
    gl_FragDepth = iz > 0.0 ? clamp(log2(1.0 / iz) / 17.0 - bias, 0.0, 1.0) : gl_FragCoord.z;
    if (flat2d > 0.5) {
        // the HUD exactly as the game draws it, in the palette's colours: what it blends with
        // is the indices under it (as the software HUD over the picture read back did)
        ivec2 at = texel();
        int s = k.y >= 0.0 ? int(k.y) : page(int(k.x), at.x, at.y);
        if (k.z >= 0.0) {
            int d = int(texelFetch(dst, ivec2(gl_FragCoord.xy), 0).r * 255.0 + 0.5);
            s = page(int(k.z), d, s);
            if (s == d) discard;
        }
        o = vec4(rgb(s), 1.0);
        m = vec4(0.0);
        return;
    }
    if (k.z < 0.0) {
        vec3 c;
        if (k.y >= 0.0) c = rgb(int(k.y));
        else if (filt != 0) c = tex(colors, k.x, 0.0).rgb;
        else c = rgb(page(int(k.x), texel().x, texel().y));
        o = vec4(c, 1.0);
        m = vec4(0.0);
        return;
    }
    vec3 add, mul;
    if (k.y >= 0.0) {
        add = texelFetch(fits, ivec2(int(k.y), 2 * int(k.z)), 0).rgb;
        mul = texelFetch(fits, ivec2(int(k.y), 2 * int(k.z) + 1), 0).rgb;
    } else {
        // blended sprites (smoke, fire, sparks) a level coarser: their pictures are dithered
        add = tex(baked, 2.0 * slot, 1.0).rgb;
        mul = tex(baked, 2.0 * slot + 1.0, 1.0).rgb * 2.0;
    }
    // transparent: no depth either (as `FS`)
    if (all(lessThan(add, vec3(0.5 / 255.0))) && all(greaterThan(mul, vec3(1.0 - 1.0 / 255.0))))
        discard;
    o = vec4(add, 0.0);
    m = vec4(mul, 1.0);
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
/// uploaded again when its bytes changed. Textures drawn in colours also in a second array
/// through the palette, with mipmaps (`colored`).
struct Pages {
    tex: glow::Texture,
    /// page address -> its layer
    layers: HashMap<u32, Page>,
    /// the list being drawn (`next_list`)
    list: u32,
    /// layer -> page address
    owners: Vec<u32>,
    next: u32,
    /// the pages in colours (made at the first use), the palette they are in, the filter
    /// set on them (`effects::filter`)
    colors: Option<glow::Texture>,
    palette: Vec<u32>,
    filter: u32,
    /// the last stamp given (a page's bytes or the palette changed)
    stamp: u32,
    /// the palette's stamp
    palette_stamp: u32,
}

struct Page {
    layer: u32,
    /// the bytes uploaded
    bytes: Box<[u8]>,
    /// the list they were last compared in
    seen: u32,
    /// whether the layer in colours is uploaded (with `Pages::palette`)
    colored: bool,
    /// changes with the bytes (`Pages::stamp`)
    stamp: u32,
}

const PAGE: usize = 0x1_0000;
const LAYERS: u32 = 256;
/// The mip levels of the pages in colours: 256 x 256 down to 1 x 1.
const MIP_LEVELS: i32 = 9;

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
                colors: None,
                palette: Vec::new(),
                filter: u32::MAX,
                stamp: 0,
                palette_stamp: 0,
            }
        }
    }

    /// The page at `a` (64 KB aligned) as a layer, uploaded if new or changed.
    /// A list starts: each page is compared again (once in it).
    fn next_list(&mut self) {
        self.list = self.list.wrapping_add(1);
    }

    /// The page at `a` as a layer, uploaded if new or changed; `colored`: in colours too.
    fn layer(&mut self, gl: &glow::Context, a: u32, colored: bool) -> u32 {
        let bytes = mem().slice(a, PAGE);
        let list = self.list;
        let p = match self.layers.get_mut(&a) {
            Some(p) => {
                if p.seen != list {
                    p.seen = list;
                    if *p.bytes != *bytes {
                        p.bytes.copy_from_slice(bytes);
                        p.colored = false;
                        self.stamp += 1;
                        p.stamp = self.stamp;
                        upload(gl, self.tex, p.layer, bytes);
                    }
                }
                p
            }
            None => {
                // a new page: the next layer, its page before forgotten
                let l = self.next;
                self.next = (self.next + 1) % LAYERS;
                let before = std::mem::replace(&mut self.owners[l as usize], a);
                if before != 0 {
                    self.layers.remove(&before);
                }
                upload(gl, self.tex, l, bytes);
                self.stamp += 1;
                self.layers.entry(a).or_insert(Page {
                    layer: l,
                    bytes: bytes.to_vec().into_boxed_slice(),
                    seen: list,
                    colored: false,
                    stamp: self.stamp,
                })
            }
        };
        if colored && !p.colored {
            p.colored = true;
            let colors = *self.colors.get_or_insert_with(|| colors_array(gl));
            let mut px: Vec<u8> =
                p.bytes.iter().flat_map(|&i| rgba(self.palette[i as usize])).collect();
            // its mipmaps made here, for this layer alone: glGenerateMipmap made them for all
            // 256 layers whenever one page changed (a tyre mark), 17..28 ms of the GPU's time
            // in one picture (the race jerked)
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(colors));
                for level in 0..MIP_LEVELS {
                    let size = 256 >> level;
                    if level > 0 {
                        px = super::blend::half(&px, size * 2);
                    }
                    gl.tex_sub_image_3d(
                        glow::TEXTURE_2D_ARRAY,
                        level,
                        0,
                        0,
                        p.layer as i32,
                        size,
                        size,
                        1,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(&px)),
                    );
                }
            }
        }
        p.layer
    }

    /// The palette (256 0RGB words) the pages are drawn in colours with: all made again when
    /// it changed.
    fn set_palette(&mut self, palette: &[u32]) {
        if self.palette != palette {
            self.palette = palette.to_vec();
            self.layers.values_mut().for_each(|p| p.colored = false);
            self.stamp += 1;
            self.palette_stamp = self.stamp;
        }
    }

    /// Before drawing in colours: the filter set.
    fn ready(&mut self, gl: &glow::Context, filter: u32) {
        let Some(colors) = self.colors else {
            return;
        };
        if self.filter != filter {
            self.filter = filter;
            set_filter(gl, colors, filter);
        }
    }
}

/// The filter of a texture array in colours (`effects::filter`).
pub fn set_filter(gl: &glow::Context, tex: glow::Texture, filter: u32) {
    unsafe {
        let t = glow::TEXTURE_2D_ARRAY;
        gl.bind_texture(t, Some(tex));
        let (min, mag) = if filter == 0 {
            (glow::NEAREST, glow::NEAREST)
        } else {
            (glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR)
        };
        gl.tex_parameter_i32(t, glow::TEXTURE_MIN_FILTER, min as i32);
        gl.tex_parameter_i32(t, glow::TEXTURE_MAG_FILTER, mag as i32);
        if has_anisotropy(gl) {
            let most = gl.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT);
            let n = (filter.max(1) as f32).min(most);
            gl.tex_parameter_f32(t, glow::TEXTURE_MAX_ANISOTROPY_EXT, n);
        }
    }
}

fn has_anisotropy(gl: &glow::Context) -> bool {
    gl.supported_extensions().iter().any(|e| e.ends_with("texture_filter_anisotropic"))
}

/// A palette entry (0RGB) as RGBA bytes.
fn rgba(c: u32) -> [u8; 4] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]
}

/// The texture array of the pages in colours: RGBA8 with mipmaps, repeating (texture places
/// wrap at 256 as the game's).
fn colors_array(gl: &glow::Context) -> glow::Texture {
    unsafe {
        let tex = gl.create_texture().expect("GL texture");
        let t = glow::TEXTURE_2D_ARRAY;
        gl.bind_texture(t, Some(tex));
        for level in 0..MIP_LEVELS {
            let n = 256 >> level;
            gl.tex_image_3d(
                t,
                level,
                glow::RGBA8 as i32,
                n,
                n,
                LAYERS as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
        }
        gl.tex_parameter_i32(t, glow::TEXTURE_MAX_LEVEL, MIP_LEVELS - 1);
        gl.tex_parameter_i32(t, glow::TEXTURE_WRAP_S, glow::REPEAT as i32);
        gl.tex_parameter_i32(t, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
        gl.tex_parameter_i32(t, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
        gl.tex_parameter_i32(t, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
        tex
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

/// The picture in colours (effects on): drawn into `fbo` (multisampled renderbuffers, or
/// `rgb` itself without anti-aliasing) with a depth of its own, `rgb` the picture shown
/// (resolved into it through `resolve`). Kept like the indices: where nothing is drawn the
/// last picture stays.
struct Colors {
    fbo: glow::Framebuffer,
    color: Option<glow::Renderbuffer>,
    depth: glow::Renderbuffer,
    rgb: glow::Texture,
    resolve: Option<glow::Framebuffer>,
    size: (u32, u32),
    samples: u32,
}

impl Colors {
    fn new(gl: &glow::Context, (w, h): (u32, u32), samples: u32) -> Colors {
        unsafe {
            let rgb = gl.create_texture().expect("GL texture");
            gl.bind_texture(glow::TEXTURE_2D, Some(rgb));
            for p in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, p, glow::NEAREST as i32);
            }
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA16F as i32,
                w as i32,
                h as i32,
                0,
                glow::RGBA,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(None),
            );
            let storage = |format| {
                let rb = gl.create_renderbuffer().expect("GL renderbuffer");
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
                if samples > 0 {
                    gl.renderbuffer_storage_multisample(
                        glow::RENDERBUFFER,
                        samples as i32,
                        format,
                        w as i32,
                        h as i32,
                    );
                } else {
                    gl.renderbuffer_storage(glow::RENDERBUFFER, format, w as i32, h as i32);
                }
                rb
            };
            let fbo = gl.create_framebuffer().expect("GL framebuffer");
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            let (color, resolve) = if samples > 0 {
                let c = storage(glow::RGBA16F);
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::RENDERBUFFER,
                    Some(c),
                );
                let r = gl.create_framebuffer().expect("GL framebuffer");
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(r));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(rgb),
                    0,
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                (Some(c), Some(r))
            } else {
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(rgb),
                    0,
                );
                (None, None)
            };
            let depth = storage(glow::DEPTH_COMPONENT32F);
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::DEPTH_ATTACHMENT,
                glow::RENDERBUFFER,
                Some(depth),
            );
            gl.disable(glow::SCISSOR_TEST);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            Colors {
                fbo,
                color,
                depth,
                rgb,
                resolve,
                size: (w, h),
                samples,
            }
        }
    }

    fn delete(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.fbo);
            if let Some(c) = self.color {
                gl.delete_renderbuffer(c);
            }
            gl.delete_renderbuffer(self.depth);
            gl.delete_texture(self.rgb);
            if let Some(r) = self.resolve {
                gl.delete_framebuffer(r);
            }
        }
    }
}

/// Lists, draws (batches) and triangles drawn since the race log's last line (`frames.rs`).
pub static LISTS: AtomicU32 = AtomicU32::new(0);
pub static BATCHES: AtomicU32 = AtomicU32::new(0);
pub static TRIS: AtomicU32 = AtomicU32::new(0);
/// Time (µs) the game's thread spent drawing a view's 3D and reading pictures back (race log).
pub static DRAW_US: AtomicU32 = AtomicU32::new(0);
pub static READ_US: AtomicU32 = AtomicU32::new(0);

/// A triangle as the order of drawing sees it: its corners and bounds (x0, y0, x1, y1) in
/// pixels, whether it reads the picture (through a blend table) and how it meets the depth.
#[derive(Clone, Copy)]
struct Drawn {
    corners: [[f32; 2]; 3],
    bounds: [f32; 4],
    blends: bool,
    depth: Depth,
}

impl Drawn {
    fn of(t: &super::scene::Tri) -> Drawn {
        Drawn::new(t.v.map(|v| [v.x, v.y]), t.table != 0, t.depth())
    }

    fn new(corners: [[f32; 2]; 3], blends: bool, depth: Depth) -> Drawn {
        let (xs, ys) = (corners.map(|c| c[0]), corners.map(|c| c[1]));
        Drawn {
            corners,
            bounds: [
                xs.into_iter().fold(f32::MAX, f32::min),
                ys.into_iter().fold(f32::MAX, f32::min),
                xs.into_iter().fold(f32::MIN, f32::max),
                ys.into_iter().fold(f32::MIN, f32::max),
            ],
            blends,
            depth,
        }
    }

    /// Whether the two may cover a pixel both: their insides meet (no edge of either parts
    /// them). Triangles that only share an edge (a sprite's two, a face's) cover none both:
    /// GL draws a pixel on a shared edge once.
    fn meets(&self, o: &Drawn) -> bool {
        let (a, b) = (self.bounds, o.bounds);
        if a[0] > b[2] || b[0] > a[2] || a[1] > b[3] || b[1] > a[3] {
            return false;
        }
        for (p, q) in [(self, o), (o, self)] {
            for k in 0..3 {
                let (c0, c1) = (p.corners[k], p.corners[(k + 1) % 3]);
                let n = [c0[1] - c1[1], c1[0] - c0[0]];
                let at = |c: [f32; 2]| n[0] * c[0] + n[1] * c[1];
                let span = |t: &Drawn| {
                    t.corners
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(lo, hi), &c| (lo.min(at(c)), hi.max(at(c))))
                };
                let ((plo, phi), (qlo, qhi)) = (span(p), span(q));
                let eps = 1e-3 * (n[0].abs() + n[1].abs());
                if phi <= qlo + eps || qhi <= plo + eps {
                    return false;
                }
            }
        }
        true
    }
}

/// A level of drawing: the bounds its blending triangles read (empty: none), its groups (the
/// triangles' count, in `Levels::order`, and how they meet the depth), one draw each.
struct Level {
    reads: [f32; 4],
    groups: Vec<(usize, Depth)>,
}

/// The triangles in the order drawn (`order`: their numbers in the list), level by level.
struct Levels {
    order: Vec<usize>,
    levels: Vec<Level>,
}

/// The grid's cells, in pixels: a triangle is compared with those whose bounds touch its cells.
const CELL: f32 = 32.0;

/// The list's triangles put into levels, so that one draw draws many: a blending triangle
/// reads the picture as it was at its draw's start (a draw's own writes are not readable in
/// it) and the depth state is one a draw. Each triangle comes after every earlier one it
/// meets (`Drawn::meets`): at the same level when it does not blend and meets the depth the
/// same way (one draw: GL keeps the order of its triangles), else at a level after theirs.
/// Triangles of one level that do not meet are drawn in any order. Before, a draw ended at
/// each blending triangle whose bounds touched an earlier one's and at each change of the
/// depth state: 70..240 draws a list in the races measured.
/// `grid`: per cell the triangles touching it (kept to save the allocations).
fn levels(tris: &[Drawn], grid: &mut Vec<Vec<u32>>) -> Levels {
    let reach = tris.iter().fold(0f32, |m, t| m.max(t.bounds[2]).max(t.bounds[3]));
    let side = ((reach.min(8192.0) + 1.0) / CELL).ceil().max(1.0) as usize;
    let cells = |b: [f32; 4]| {
        let c = |v: f32| (((v / CELL).floor()).max(0.0) as usize).min(side - 1);
        (c(b[0])..=c(b[2]), c(b[1])..=c(b[3]))
    };
    grid.iter_mut().for_each(Vec::clear);
    grid.resize_with(side * side, Vec::new);
    let mut level: Vec<(i32, Depth)> = Vec::with_capacity(tris.len());
    // the triangle last compared with each (once each, though in several cells)
    let mut seen = vec![u32::MAX; tris.len()];
    for (n, t) in tris.iter().enumerate() {
        let (xs, ys) = cells(t.bounds);
        let mut l = 0;
        for y in ys.clone() {
            for x in xs.clone() {
                for &k in &grid[y * side + x] {
                    let k = k as usize;
                    if seen[k] != n as u32 && {
                        seen[k] = n as u32;
                        tris[k].meets(t)
                    } {
                        let (lk, dk) = level[k];
                        l = l.max(lk + (t.blends || dk != t.depth) as i32);
                    }
                }
            }
        }
        for y in ys {
            for x in xs.clone() {
                grid[y * side + x].push(n as u32);
            }
        }
        level.push((l, t.depth));
    }
    let mut order: Vec<usize> = (0..tris.len()).collect();
    order.sort_by_key(|&n| (level[n].0, level[n].1 as u8));
    const NONE: [f32; 4] = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut levels: Vec<Level> = Vec::new();
    let mut last = None;
    for &n in &order {
        let (l, d) = level[n];
        let t = &tris[n];
        if last.is_none_or(|(ll, _)| ll != l) {
            levels.push(Level { reads: NONE, groups: Vec::new() });
        }
        let lv = levels.last_mut().unwrap();
        if last != Some((l, d)) {
            lv.groups.push((0, d));
        }
        lv.groups.last_mut().unwrap().0 += 1;
        if t.blends {
            let (r, b) = (&mut lv.reads, t.bounds);
            *r = [r[0].min(b[0]), r[1].min(b[1]), r[2].max(b[2]), r[3].max(b[3])];
        }
        last = Some((l, d));
    }
    Levels { order, levels }
}

pub struct Renderer {
    prog: glow::Program,
    color_prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    pages: Pages,
    /// the blend tables in colours (made at the first use)
    blends: Option<Blends>,
    target: Option<Target>,
    colors: Option<Colors>,
    /// the palette as a texture (256 x 1), for the colours
    pal: glow::Texture,
    max_samples: u32,
    verts: Vec<Vertex>,
    /// the geometry moved by this many pixels (x, y)
    shift: (f32, f32),
    /// blending primitives read the picture itself after a texture barrier, not a copy of it
    barrier: bool,
    /// `levels`' grid, kept between lists
    grid: Vec<Vec<u32>>,
    /// the palette the colours are drawn with (effects on)
    palette: Option<Vec<u32>>,
}

impl Renderer {
    pub fn new(gl: &glow::Context) -> Renderer {
        unsafe {
            let prog = compile(gl, VS, FS);
            let color_prog = compile(gl, VS, FS_COLOR);
            let vao = gl.create_vertex_array().expect("GL vertex array");
            let vbo = gl.create_buffer().expect("GL buffer");
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let stride = size_of::<Vertex>() as i32;
            let attributes =
                [(0, 2, 0), (1, 3, 8), (2, 3, 20), (3, 2, 32), (4, 4, 40), (5, 1, 56), (6, 4, 60), (7, 1, 76)];
            for (i, n, at) in attributes {
                gl.enable_vertex_attrib_array(i);
                gl.vertex_attrib_pointer_f32(i, n, glow::FLOAT, false, stride, at);
            }
            gl.bind_vertex_array(None);
            Renderer {
                prog,
                color_prog,
                vao,
                vbo,
                pages: Pages::new(gl),
                blends: None,
                target: None,
                colors: None,
                pal: win32::platform::gl::texture(gl, false),
                max_samples: gl.get_parameter_i32(glow::MAX_SAMPLES).max(0) as u32,
                verts: Vec::new(),
                shift: SHIFT,
                barrier: has_texture_barrier(),
                grid: Vec::new(),
                palette: None,
            }
        }
    }

    /// Draw `scene` into the target of w x h (made anew at another size) and read its clip
    /// rectangle back into `frame` (the frame buffer: rows `pitch` bytes apart, from its first).
    /// `effects`: in colours too (anti-aliasing, filtering; `effects.rs`), shown over the frame
    /// where it keeps the indices drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        gl: &glow::Context,
        scene: &Scene,
        w: u32,
        h: u32,
        frame: &mut [u8],
        pitch: u32,
        effects: bool,
    ) -> bool {
        let Some(r) = self.draw_world(gl, scene, w, h, effects) else {
            return false;
        };
        if frame.len() < (r[3] as u32 * pitch + r[2] as u32 + 1) as usize {
            return false;
        }
        self.finish(gl, &[r], false);
        self.read_back(gl, r, frame, pitch);
        true
    }

    /// A view's 3D drawn into the target of w x h, not read back; its rectangle drawn (x0, y0,
    /// x1, y1 inclusive), None when empty.
    pub fn draw_world(
        &mut self,
        gl: &glow::Context,
        scene: &Scene,
        w: u32,
        h: u32,
        effects: bool,
    ) -> Option<[i32; 4]> {
        let began = std::time::Instant::now();
        let [x0, y0, x1, y1] = scene.clip;
        let r = [x0.max(0), y0.max(0), x1.min(w as i32 - 1), y1.min(h as i32 - 1)];
        if r[2] < r[0] || r[3] < r[1] {
            return None;
        }
        self.begin(gl, w, h, effects);
        self.submit(gl, &scene.tris, r, true);
        DRAW_US.fetch_add(began.elapsed().as_micros() as u32, Ordering::Relaxed);
        Some(r)
    }

    /// Triangles drawn over what the target has, without depth, each in its own clip (the
    /// HUD's: its vertices' `clip`), in their order.
    pub fn draw_over(&mut self, gl: &glow::Context, tris: &[Tri], w: u32, h: u32, effects: bool) {
        if tris.is_empty() {
            return;
        }
        self.begin(gl, w, h, effects);
        self.submit(gl, tris, [0, 0, w as i32 - 1, h as i32 - 1], false);
    }

    /// The picture done for the rectangles drawn: the colours resolved and handed to the
    /// present (`window::set_layer`, gathered over the frame's views). `own`: the frame shows
    /// the target's indices (and colours) in them, whatever the frame buffer has (nothing was
    /// read back); else the colours where the frame keeps the indices drawn.
    pub fn finish(&mut self, gl: &glow::Context, rects: &[[i32; 4]], own: bool) {
        let Some(t) = self.target.as_ref() else {
            return;
        };
        let mut layer = window::take_layer().filter(|l| l.size == t.size && l.own == own);
        if let (Some(c), Some(p)) = (self.colors.as_ref(), self.palette.as_ref()) {
            unsafe {
                if let Some(r) = c.resolve {
                    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(c.fbo));
                    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(r));
                    for &[x0, y0, x1, y1] in rects {
                        let (bx1, by1) = (x1 + 1, y1 + 1);
                        gl.blit_framebuffer(
                            x0,
                            y0,
                            bx1,
                            by1,
                            x0,
                            y0,
                            bx1,
                            by1,
                            glow::COLOR_BUFFER_BIT,
                            glow::NEAREST,
                        );
                    }
                    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                }
            }
            let l = layer.get_or_insert_with(|| Layer {
                before: t.tex,
                rgb: Some(c.rgb),
                size: t.size,
                rects: Vec::new(),
                palette: p.clone(),
                own,
            });
            l.rects.extend_from_slice(rects);
        } else if own {
            let l = layer.get_or_insert_with(|| Layer {
                before: t.tex,
                rgb: None,
                size: t.size,
                rects: Vec::new(),
                palette: Vec::new(),
                own,
            });
            l.rects.extend_from_slice(rects);
        }
        window::set_layer(layer);
    }

    /// The target's rectangle `r` into the frame buffer, row for row as it has them.
    pub fn read_back(&self, gl: &glow::Context, r: [i32; 4], frame: &mut [u8], pitch: u32) {
        let [x0, y0, x1, y1] = r;
        let (sw, sh) = (x1 - x0 + 1, y1 - y0 + 1);
        if self.target.is_none()
            || sw <= 0
            || sh <= 0
            || frame.len() < (y1 as u32 * pitch + x1 as u32 + 1) as usize
        {
            return;
        }
        let t = self.target.as_ref().unwrap();
        let read = std::time::Instant::now();
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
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
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        READ_US.fetch_add(read.elapsed().as_micros() as u32, Ordering::Relaxed);
    }

    /// The target (and the colours, with effects) ready at w x h, the palette set.
    fn begin(&mut self, gl: &glow::Context, w: u32, h: u32, effects: bool) {
        // the colours need the palette
        self.palette = effects
            .then(win32::platform::ddraw::primary_palette)
            .flatten()
            .map(|mut p| {
                p.resize(256, 0);
                p
            });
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
                gl.disable(glow::SCISSOR_TEST);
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
            let samples = super::effects::msaa().min(self.max_samples);
            if self.palette.is_none()
                || self.colors.as_ref().is_some_and(|c| c.size != (w, h) || c.samples != samples)
            {
                if let Some(c) = self.colors.take() {
                    c.delete(gl);
                }
            }
            if let Some(p) = &self.palette {
                if self.colors.is_none() {
                    self.colors = Some(Colors::new(gl, (w, h), samples));
                }
                self.pages.set_palette(p);
                win32::platform::gl::upload(gl, self.pal, p, 256, 1);
            }
            if self.colors.is_some() {
                let b = self.blends.get_or_insert_with(|| Blends::new(gl));
                b.set_palette(self.pages.palette_stamp);
            }
        }
    }

    /// `tris` drawn into the target (and the colours) in the scissor rectangle `r`. `world`: a
    /// view's 3D, with the depth (anew for it); else over what is there, without.
    fn submit(&mut self, gl: &glow::Context, tris: &[Tri], r: [i32; 4], world: bool) {
        let [x0, y0, x1, y1] = r;
        let (sw, sh) = (x1 - x0 + 1, y1 - y0 + 1);
        let filter = super::effects::filter();
        let colored = self.colors.is_some();
        unsafe {
            let t = self.target.as_ref().unwrap();
            // the corners with their pages' layers
            self.pages.next_list();
            self.verts.clear();
            let boxes: Vec<Drawn> = tris.iter().map(Drawn::of).collect();
            let levels = levels(&boxes, &mut self.grid);
            let step = SAME_DEPTH.log2() / 17.0 / tris.len().max(1) as f32;
            for &n in &levels.order {
                let tri = &tris[n];
                let page = if tri.page != 0 {
                    // through a blend table the colours are baked from the indices (`blend.rs`)
                    self.pages.layer(gl, tri.page, colored && tri.table == 0) as f32
                } else {
                    0.0
                };
                let table = if tri.table != 0 {
                    self.pages.layer(gl, tri.table, false) as f32
                } else {
                    -1.0
                };
                // in colours a blend table is its fits, a texture through one baked
                let mut baked = 0.0;
                if colored && tri.table != 0 {
                    let (pages, b) = (&self.pages, self.blends.as_mut().unwrap());
                    let t = &pages.layers[&tri.table];
                    if tri.page == 0 {
                        b.table(gl, table as u32, t.stamp, &t.bytes, &pages.palette);
                    } else {
                        let p = &pages.layers[&tri.page];
                        baked = b.slot(gl, &p.bytes, p.stamp, &t.bytes, t.stamp, &pages.palette) as f32;
                    }
                }
                for mut v in tri.v {
                    v.page = page;
                    v.table = table;
                    v.baked = baked;
                    v.bias = n as f32 * step;
                    if tri.depth() == Depth::Test {
                        v.bias += TEST_NEARER.log2() / 17.0;
                    }
                    self.verts.push(v);
                }
            }
            if colored {
                self.pages.ready(gl, filter);
                self.blends.as_mut().unwrap().set_filter(gl, filter);
            }
            let colors = self.colors.as_ref();
            let (w, h) = t.size;
            gl.viewport(0, 0, w as i32, h as i32);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x0, y0, sw, sh);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
            gl.color_mask(true, true, true, true);
            // the depth anew for each view (the picture is kept, see above)
            if world {
                gl.depth_mask(true);
                gl.clear_depth_f32(1.0);
                if let Some(c) = colors {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(c.fbo));
                    gl.clear(glow::DEPTH_BUFFER_BIT);
                }
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
                gl.clear(glow::DEPTH_BUFFER_BIT);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
            gl.depth_func(glow::LEQUAL);
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            let bytes = std::slice::from_raw_parts(
                self.verts.as_ptr() as *const u8,
                self.verts.len() * size_of::<Vertex>(),
            );
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STREAM_DRAW);
            // units: 0 the pages, 1 the indices drawn, 2 the pages in colours, 3 the palette,
            // 4 the textures baked through blend tables, 5 the tables' fits
            if colored {
                let b = self.blends.as_ref().unwrap();
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.pages.colors);
                gl.active_texture(glow::TEXTURE3);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.pal));
                gl.active_texture(glow::TEXTURE4);
                gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(b.baked_texture()));
                gl.active_texture(glow::TEXTURE5);
                gl.bind_texture(glow::TEXTURE_2D, Some(b.fits_texture()));
            }
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(if self.barrier { t.tex } else { t.dst }));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.pages.tex));
            let progs: &[glow::Program] =
                if colored { &[self.prog, self.color_prog] } else { &[self.prog] };
            for &prog in progs {
                gl.use_program(Some(prog));
                gl.uniform_1_i32(uniform(gl, prog, "pages").as_ref(), 0);
                gl.uniform_1_i32(uniform(gl, prog, "dst").as_ref(), 1);
                gl.uniform_2_f32(uniform(gl, prog, "size").as_ref(), w as f32, h as f32);
                gl.uniform_2_f32(uniform(gl, prog, "shift").as_ref(), self.shift.0, self.shift.1);
            }
            if colored {
                let prog = self.color_prog;
                gl.uniform_1_i32(uniform(gl, prog, "colors").as_ref(), 2);
                gl.uniform_1_i32(uniform(gl, prog, "pal").as_ref(), 3);
                gl.uniform_1_i32(uniform(gl, prog, "baked").as_ref(), 4);
                gl.uniform_1_i32(uniform(gl, prog, "fits").as_ref(), 5);
                gl.uniform_1_i32(uniform(gl, prog, "filtered").as_ref(), (filter > 0) as i32);
            }
            gl.use_program(Some(self.prog));
            // level by level (`levels`): before a level with blending triangles the picture
            // is made readable (a texture barrier, else a copy of what they read), then each
            // of its groups is one draw
            let barrier = self.barrier;
            let (prog, color_prog) = (self.prog, self.color_prog);
            let mut at = 0;
            for level in &levels.levels {
                let [rx0, ry0, rx1, ry1] = level.reads;
                let rx0 = (rx0.floor() as i32 - 1).max(x0);
                let ry0 = (ry0.floor() as i32 - 1).max(y0);
                let rx1 = (rx1.ceil() as i32 + 1).min(x0 + sw);
                let ry1 = (ry1.ceil() as i32 + 1).min(y0 + sh);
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
                for &(count, depth) in &level.groups {
                    BATCHES.fetch_add(1, Ordering::Relaxed);
                    if depth == Depth::None {
                        gl.disable(glow::DEPTH_TEST);
                    } else {
                        gl.enable(glow::DEPTH_TEST);
                        gl.depth_mask(depth == Depth::Write);
                    }
                    let (first, count) = (3 * at as i32, 3 * count as i32);
                    at += count as usize / 3;
                    // the colours first: they read the indices as they were at the level's start
                    if let Some(c) = colors {
                        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(c.fbo));
                        gl.use_program(Some(color_prog));
                        gl.enable(glow::BLEND);
                        gl.blend_func(glow::ONE, glow::SRC1_COLOR);
                        gl.draw_arrays(glow::TRIANGLES, first, count);
                        gl.disable(glow::BLEND);
                        gl.use_program(Some(prog));
                        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
                    }
                    gl.draw_arrays(glow::TRIANGLES, first, count);
                }
            }
            if world {
                LISTS.fetch_add(1, Ordering::Relaxed);
                TRIS.fetch_add(tris.len() as u32, Ordering::Relaxed);
            }
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(true);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pair that may share a pixel keeps its order; a blending triangle, or one of
    /// another depth state, is a level after the earlier one.
    #[test]
    fn levels_keep_the_order_where_it_counts() {
        let mut seed = 12345u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) % n
        };
        let tris: Vec<Drawn> = (0..600)
            .map(|_| {
                let (x, y) = (next(1300) as f32 - 20.0, next(800) as f32 - 20.0);
                let mut c = || [x + next(120) as f32, y + next(90) as f32];
                let corners = [c(), c(), c()];
                let depth = [Depth::None, Depth::Test, Depth::Write][next(3) as usize];
                Drawn::new(corners, next(4) == 0, depth)
            })
            .collect();
        let mut grid = Vec::new();
        let l = levels(&tris, &mut grid);
        // each triangle's place in the order and its level
        let mut place = vec![(0, 0); tris.len()];
        let mut at = 0;
        for (k, level) in l.levels.iter().enumerate() {
            for &(count, depth) in &level.groups {
                for &n in &l.order[at..at + count] {
                    assert!(tris[n].depth == depth);
                    place[n] = (at, k);
                    at += 1;
                }
            }
        }
        assert_eq!(at, tris.len());
        assert!(l.levels.len() < tris.len() / 2);
        // a sprite's two triangles (one edge shared) do not meet, one over it does
        let d = |c: [[f32; 2]; 3]| Drawn::new(c, true, Depth::None);
        let (a, b) = (d([[0., 0.], [8., 0.], [8., 8.]]), d([[0., 0.], [8., 8.], [0., 8.]]));
        assert!(!a.meets(&b) && !b.meets(&a));
        assert!(a.meets(&d([[1., 1.], [9., 1.], [5., 9.]])));
        for t in 0..tris.len() {
            for u in 0..t {
                if tris[u].meets(&tris[t]) {
                    assert!(place[u].0 < place[t].0, "{u} before {t}");
                    if tris[t].blends || tris[t].depth != tris[u].depth {
                        assert!(place[u].1 < place[t].1, "{u} a level before {t}");
                    }
                    if tris[t].blends {
                        let r = l.levels[place[t].1].reads;
                        let b = tris[t].bounds;
                        assert!(r[0] <= b[0] && r[1] <= b[1] && r[2] >= b[2] && r[3] >= b[3]);
                    }
                }
            }
        }
    }
}
