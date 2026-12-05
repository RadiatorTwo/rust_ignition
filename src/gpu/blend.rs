//! The game's blend tables as GL blending, for the picture in colours (`render.rs`, effects
//! on). A table gives for a destination index d and a source index s the index drawn
//! (`table[s * 256 + d]`): the nearest palette colour to some mix of the two, so over a
//! textured ground smoke and fire came out as noise (each pixel's index of the ground picks
//! another entry), and they read the indices, not the filtered, anti-aliased colours.
//!
//! For each s and channel the colours a table gives are fitted as `add + mul * destination`
//! (least squares over the destinations; those it saturates at left out, the sum may go over
//! 1 and is clamped when shown). Transparent texels come out as (0, 1), opaque ones as (their
//! colour, 0), shadows darken, smoke lightens, fire brightens. Drawn with dual-source blending
//! (ONE, SRC1_COLOR) over the colours. A blended texture is baked through its table into two
//! layers (add, mul) with mipmaps, so it is filtered like the others; flat blended primitives
//! read their colour's fit from a texture of the tables' fits.

use glow::HasContext;
use std::collections::HashMap;

/// A fitted source index: what it adds and how much of the destination it keeps (0..`MUL`).
#[derive(Clone, Copy)]
pub struct Fit {
    pub add: [f32; 3],
    pub mul: [f32; 3],
}

/// The most of the destination a fit keeps: the baked layers hold mul / MUL in a byte.
const MUL: f32 = 2.0;

/// A palette entry (0RGB) as 0..255 floats.
fn rgb(c: u32) -> [f32; 3] {
    [(c >> 16 & 0xff) as f32, (c >> 8 & 0xff) as f32, (c & 0xff) as f32]
}

/// The fits of `table` (64 KB) through `palette` (256 0RGB words), one per source index.
/// Destinations 0 (black) and 255 are left out: the tables keep both as they are.
pub fn fit(table: &[u8], palette: &[u32]) -> Vec<Fit> {
    let dst: Vec<[f32; 3]> = (1..255).map(|d| rgb(palette[d])).collect();
    (0..256)
        .map(|s| {
            let row = &table[s * 256..s * 256 + 256];
            if row.iter().enumerate().all(|(d, &r)| r as usize == d) {
                return Fit { add: [0.0; 3], mul: [1.0; 3] };
            }
            let out: Vec<[f32; 3]> = row[1..255].iter().map(|&r| rgb(palette[r as usize])).collect();
            let mut f = Fit { add: [0.0; 3], mul: [0.0; 3] };
            for c in 0..3 {
                // a line through the points the table does not saturate (all if too few)
                let mut pts: Vec<(f32, f32)> =
                    dst.iter().zip(&out).map(|(x, y)| (x[c], y[c])).filter(|p| p.1 < 250.0).collect();
                if pts.len() < 8 {
                    pts = dst.iter().zip(&out).map(|(x, y)| (x[c], y[c])).collect();
                }
                let n = pts.len() as f32;
                let (mx, my) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / n, a.1 + p.1 / n));
                let (cov, var) = pts.iter().fold((0.0, 0.0), |a, p| {
                    (a.0 + (p.0 - mx) * (p.1 - my), a.1 + (p.0 - mx) * (p.0 - mx))
                });
                let mul = if var > 0.0 { (cov / var).clamp(0.0, MUL) } else { 0.0 };
                f.mul[c] = mul;
                f.add[c] = ((my - mul * mx) / 255.0).clamp(0.0, 1.0);
            }
            f
        })
        .collect()
}

/// Fits of the blend tables and textures baked through them, made as they are used. Pages and
/// tables are known by a stamp that changes with their bytes (`render::Pages`), the palette
/// too: another palette makes all anew.
pub struct Blends {
    /// add and mul of each table layer's fits: rows 2 l and 2 l + 1 (RGBA32F, 256 wide)
    fits_tex: glow::Texture,
    /// the table stamp each layer's rows were made from
    rows: Vec<u32>,
    /// table stamp -> its fits
    tables: HashMap<u32, Vec<Fit>>,
    /// baked textures: layers 2 n (add) and 2 n + 1 (mul / MUL), RGBA8 with mipmaps
    baked: glow::Texture,
    /// (page stamp, table stamp) -> its slot n, and each slot's key
    combos: HashMap<(u32, u32), u32>,
    owners: Vec<(u32, u32)>,
    next: u32,
    palette: u32,
    /// the filter set on `baked`
    filter: u32,
}

/// Table layers (as `render::LAYERS`) and baked slots.
const TABLES: u32 = 256;
const SLOTS: u32 = 64;
const LEVELS: i32 = 9;

impl Blends {
    pub fn new(gl: &glow::Context) -> Blends {
        unsafe {
            let fits_tex = gl.create_texture().expect("GL texture");
            gl.bind_texture(glow::TEXTURE_2D, Some(fits_tex));
            for p in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, p, glow::NEAREST as i32);
            }
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA32F as i32,
                256,
                2 * TABLES as i32,
                0,
                glow::RGBA,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(None),
            );
            let baked = gl.create_texture().expect("GL texture");
            let t = glow::TEXTURE_2D_ARRAY;
            gl.bind_texture(t, Some(baked));
            for level in 0..LEVELS {
                let n = 256 >> level;
                gl.tex_image_3d(
                    t,
                    level,
                    glow::RGBA8 as i32,
                    n,
                    n,
                    2 * SLOTS as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
            }
            gl.tex_parameter_i32(t, glow::TEXTURE_MAX_LEVEL, LEVELS - 1);
            gl.tex_parameter_i32(t, glow::TEXTURE_WRAP_S, glow::REPEAT as i32);
            gl.tex_parameter_i32(t, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
            Blends {
                fits_tex,
                rows: vec![0; TABLES as usize],
                tables: HashMap::new(),
                baked,
                combos: HashMap::new(),
                owners: vec![(0, 0); SLOTS as usize],
                next: 0,
                palette: 0,
                filter: u32::MAX,
            }
        }
    }

    pub fn fits_texture(&self) -> glow::Texture {
        self.fits_tex
    }

    pub fn baked_texture(&self) -> glow::Texture {
        self.baked
    }

    /// The filter of the baked textures (`effects::filter`).
    pub fn set_filter(&mut self, gl: &glow::Context, filter: u32) {
        if self.filter != filter {
            self.filter = filter;
            super::render::set_filter(gl, self.baked, filter);
        }
    }

    /// Before a list: the palette's stamp (another one forgets all made).
    pub fn set_palette(&mut self, stamp: u32) {
        if self.palette != stamp {
            self.palette = stamp;
            self.tables.clear();
            self.rows.fill(0);
            self.combos.clear();
            self.owners.fill((0, 0));
        }
    }

    fn fits(&mut self, stamp: u32, table: &[u8], palette: &[u32]) -> &[Fit] {
        // stamps of tables no longer used pile up only while pages change
        if self.tables.len() > 64 && !self.tables.contains_key(&stamp) {
            self.tables.clear();
        }
        self.tables.entry(stamp).or_insert_with(|| fit(table, palette))
    }

    /// The table at `layer` (bytes `table`, `stamp`) has its fits in the rows of that layer.
    pub fn table(&mut self, gl: &glow::Context, layer: u32, stamp: u32, table: &[u8], palette: &[u32]) {
        if self.rows[layer as usize] == stamp {
            return;
        }
        self.rows[layer as usize] = stamp;
        let fits = self.fits(stamp, table, palette);
        let add = fits.iter().flat_map(|f| [f.add[0], f.add[1], f.add[2], 0.0]);
        let mul = fits.iter().flat_map(|f| [f.mul[0], f.mul[1], f.mul[2], 1.0]);
        let px: Vec<f32> = add.chain(mul).collect();
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.fits_tex));
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                2 * layer as i32,
                256,
                2,
                glow::RGBA,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(bytes(&px))),
            );
        }
    }

    /// The slot of the texture `page` through `table` (with their stamps), baked if new.
    #[allow(clippy::too_many_arguments)]
    pub fn slot(
        &mut self,
        gl: &glow::Context,
        page: &[u8],
        page_stamp: u32,
        table: &[u8],
        table_stamp: u32,
        palette: &[u32],
    ) -> u32 {
        let key = (page_stamp, table_stamp);
        if let Some(&n) = self.combos.get(&key) {
            return n;
        }
        let n = self.next;
        self.next = (self.next + 1) % SLOTS;
        let before = std::mem::replace(&mut self.owners[n as usize], key);
        self.combos.remove(&before);
        self.combos.insert(key, n);
        let fits = self.fits(table_stamp, table, palette).to_vec();
        let byte = |v: f32| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        let mut add: Vec<u8> = Vec::with_capacity(4 * page.len());
        let mut mul: Vec<u8> = Vec::with_capacity(4 * page.len());
        for &s in page {
            let f = &fits[s as usize];
            add.extend(f.add.map(byte).into_iter().chain([255]));
            mul.extend(f.mul.map(|m| byte(m / MUL)).into_iter().chain([255]));
        }
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.baked));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (k, mut px) in [add, mul].into_iter().enumerate() {
                for level in 0..LEVELS {
                    let size = 256 >> level;
                    if level > 0 {
                        px = half(&px, size * 2);
                    }
                    gl.tex_sub_image_3d(
                        glow::TEXTURE_2D_ARRAY,
                        level,
                        0,
                        0,
                        (2 * n) as i32 + k as i32,
                        size,
                        size,
                        1,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(&px)),
                    );
                }
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }
        n
    }
}

/// An RGBA8 picture of `n` x `n` halved (the mean of each 2 x 2).
pub fn half(px: &[u8], n: i32) -> Vec<u8> {
    let n = n as usize;
    let m = n / 2;
    let mut out = vec![0; m * m * 4];
    for y in 0..m {
        for x in 0..m {
            for c in 0..4 {
                let at = |xx: usize, yy: usize| px[(yy * n + xx) * 4 + c] as u32;
                let s = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1)
                    + at(2 * x + 1, 2 * y + 1);
                out[(y * m + x) * 4 + c] = ((s + 2) / 4) as u8;
            }
        }
    }
    out
}

fn bytes(v: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}
