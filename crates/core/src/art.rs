//! Pictures: storing them, reading their colour, and preparing them for the screen.
//!
//! Everything expensive (scaling, rounded corners, shadows, fades) happens once,
//! here, on a worker thread. The window then only copies finished pixels, which is
//! what keeps scrolling smooth without a graphics driver in memory.

use fast_image_resize::{images::Image as FirImage, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{RgbImage, RgbaImage};
use std::path::{Path, PathBuf};

pub fn dir() -> PathBuf {
    marquee_sys::paths::art()
}
pub fn cover(id: i64) -> PathBuf {
    dir().join(format!("{id}-cover.jpg"))
}
pub fn hero(id: i64) -> PathBuf {
    dir().join(format!("{id}-hero.jpg"))
}
pub fn logo(id: i64) -> PathBuf {
    dir().join(format!("{id}-logo.png"))
}
pub fn phone(id: i64) -> PathBuf {
    dir().join(format!("{id}-phone.jpg"))
}

pub fn load(path: &Path) -> Option<RgbImage> {
    decode(&std::fs::read(path).ok()?)
}

pub fn decode(b: &[u8]) -> Option<RgbImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?;
    let mut l = image::Limits::default();
    l.max_image_width = Some(12_000);
    l.max_image_height = Some(12_000);
    l.max_alloc = Some(256 << 20);
    r.limits(l);
    Some(r.decode().ok()?.into_rgb8())
}

fn scale(src: &[u8], (sw, sh): (u32, u32), w: u32, h: u32, crop: (f64, f64, f64, f64), t: PixelType) -> Option<Vec<u8>> {
    let from = FirImage::from_vec_u8(sw, sh, src.to_vec(), t).ok()?;
    let mut to = FirImage::new(w.max(1), h.max(1), t);
    let o = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(fast_image_resize::FilterType::CatmullRom))
        .crop(crop.0, crop.1, crop.2, crop.3);
    Resizer::new().resize(&from, &mut to, &o).ok()?;
    Some(to.into_vec())
}

/// Scale to fill `w`×`h`, cutting off what doesn't fit. `focus` is which part of the
/// height to keep: 0 the top, 1 the bottom.
pub fn fill(src: &RgbImage, w: u32, h: u32, focus: f64) -> Option<RgbImage> {
    let (sw, sh) = (src.width() as f64, src.height() as f64);
    let k = (w as f64 / sw).max(h as f64 / sh);
    let (cw, ch) = ((w as f64 / k).min(sw), (h as f64 / k).min(sh));
    let v = scale(src.as_raw(), src.dimensions(), w, h, ((sw - cw) / 2.0, (sh - ch) * focus, cw, ch), PixelType::U8x3)?;
    RgbImage::from_raw(w.max(1), h.max(1), v)
}

/// Scale to fit inside `w`×`h`, keeping transparency.
pub fn fit_rgba(src: &RgbaImage, w: u32, h: u32) -> Option<RgbaImage> {
    let k = (w as f64 / src.width() as f64).min(h as f64 / src.height() as f64);
    let (tw, th) = (((src.width() as f64 * k).round() as u32).max(1), ((src.height() as f64 * k).round() as u32).max(1));
    let v = scale(src.as_raw(), src.dimensions(), tw, th, (0.0, 0.0, src.width() as f64, src.height() as f64), PixelType::U8x4)?;
    RgbaImage::from_raw(tw, th, v)
}

pub fn save_jpeg(img: &RgbImage, to: &Path, quality: u8) -> std::io::Result<()> {
    let mut b = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, quality).encode_image(img).map_err(std::io::Error::other)?;
    marquee_sys::files::write_atomic(to, &b)
}

/// Store a cover, plus the small copy a paired phone uses.
pub fn store_cover(id: i64, img: &RgbImage) -> std::io::Result<()> {
    let bad = || std::io::Error::other("the picture couldn't be scaled");
    save_jpeg(&fill(img, 600, 900, 0.3).ok_or_else(bad)?, &cover(id), 90)?;
    save_jpeg(&fill(img, 240, 360, 0.3).ok_or_else(bad)?, &phone(id), 82)
}

pub fn store_hero(id: i64, img: &RgbImage) -> std::io::Result<()> {
    let w = img.width().min(2560);
    let h = (img.height() as f64 * w as f64 / img.width() as f64).round() as u32;
    save_jpeg(&fill(img, w, h, 0.5).ok_or_else(|| std::io::Error::other("the picture couldn't be scaled"))?, &hero(id), 88)
}

/// Logos arrive with wide empty borders. Trim them so they line up with text.
pub fn store_logo(id: i64, bytes: &[u8]) -> std::io::Result<()> {
    let img = image::load_from_memory(bytes).map_err(std::io::Error::other)?.into_rgba8();
    let (mut x0, mut y0, mut x1, mut y1) = (img.width(), img.height(), 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 12 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return Err(std::io::Error::other("the logo is empty"));
    }
    let cut = image::imageops::crop_imm(&img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    let cut = if cut.width() > 900 || cut.height() > 420 { fit_rgba(&cut, 900, 420).unwrap_or(cut) } else { cut };
    let mut b = std::io::Cursor::new(Vec::new());
    cut.write_to(&mut b, image::ImageFormat::Png).map_err(std::io::Error::other)?;
    marquee_sys::files::write_atomic(&logo(id), b.get_ref())
}

pub fn remove(id: i64) {
    for p in [cover(id), hero(id), logo(id), phone(id)] {
        let _ = std::fs::remove_file(p);
    }
}

// Colour

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lch {
    pub l: f32,
    pub c: f32,
    /// Degrees.
    pub h: f32,
}

fn lin(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn to_lch(rgb: [u8; 3]) -> Lch {
    let [r, g, b] = rgb.map(lin);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    Lch { l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, c: a.hypot(bb), h: bb.atan2(a).to_degrees().rem_euclid(360.0) }
}

/// Back to sRGB. Colours a screen can't show lose saturation, not hue.
pub fn from_lch(v: Lch) -> [u8; 3] {
    let try_c = |c: f32| {
        let (a, b) = (c * v.h.to_radians().cos(), c * v.h.to_radians().sin());
        let l = (v.l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (v.l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s = (v.l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    };
    let mut c = v.c;
    let mut rgb = try_c(c);
    for _ in 0..24 {
        if rgb.iter().all(|x| (-0.001..=1.001).contains(x)) {
            break;
        }
        c *= 0.88;
        rgb = try_c(c);
    }
    rgb.map(|x| {
        let x = x.clamp(0.0, 1.0);
        let e = if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (e * 255.0).round() as u8
    })
}

/// The colour a picture is remembered by: common *and* vivid, not merely common.
/// Returned with its own lightness; the interface picks lighter and darker versions.
pub fn dominant(img: &RgbImage) -> [u8; 3] {
    // Squash rather than crop: the telling colour is often at the edge of a wide panel.
    let whole = (0.0, 0.0, img.width() as f64, img.height() as f64);
    let small = scale(img.as_raw(), img.dimensions(), 64, 64, whole, PixelType::U8x3).and_then(|v| RgbImage::from_raw(64, 64, v));
    let Some(s) = small else { return [120, 130, 150] };
    let mut bins = [(0f32, 0f32, 0f32, 0f32, 0f32); 24];
    for p in s.pixels() {
        let v = to_lch(p.0);
        if !(0.18..0.96).contains(&v.l) {
            continue;
        }
        let w = v.c.powf(1.4) * (1.0 - (v.l - 0.62).abs());
        let b = &mut bins[((v.h / 15.0) as usize).min(23)];
        let (sin, cos) = v.h.to_radians().sin_cos();
        *b = (b.0 + w, b.1 + w * cos, b.2 + w * sin, b.3 + w * v.l, b.4 + w * v.c);
    }
    // A colour split across two neighbouring bins should still win.
    let total = |i: usize| bins[i].0 + 0.5 * (bins[(i + 1) % 24].0 + bins[(i + 23) % 24].0);
    let best = (0..24).max_by(|a, b| total(*a).total_cmp(&total(*b))).unwrap_or(0);
    let b = bins[best];
    if b.0 < 1.5 {
        // Black and white art: stay neutral instead of inventing a hue.
        return [138, 142, 152];
    }
    from_lch(Lch { l: b.3 / b.0, c: b.4 / b.0, h: b.2.atan2(b.1).to_degrees().rem_euclid(360.0) })
}

/// A steady colour for a game without art, chosen by its name.
pub fn colour_for_name(name: &str) -> [u8; 3] {
    let h = name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    from_lch(Lch { l: 0.62, c: 0.11, h: (h % 360) as f32 })
}

pub fn pack(c: [u8; 3]) -> u32 {
    (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}
pub fn unpack(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// The colours the interface takes from a game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    /// Window background: nearly black, with a breath of the game's hue.
    pub floor: [u8; 3],
    /// The lit colour: Play button, focus rings, chart bars.
    pub light: [u8; 3],
    /// Text on top of `light`.
    pub on_light: [u8; 3],
    /// Panels that sit above the floor.
    pub raised: [u8; 3],
}

pub fn tones(accent: [u8; 3], black: bool) -> Tones {
    let a = to_lch(accent);
    let vivid = (a.c / 0.12).min(1.0);
    let floor = if black { [0, 0, 0] } else { from_lch(Lch { l: 0.195, c: 0.022 * vivid, h: a.h }) };
    Tones {
        floor,
        raised: from_lch(Lch { l: if black { 0.19 } else { 0.255 }, c: 0.026 * vivid, h: a.h }),
        light: from_lch(Lch { l: 0.86, c: (a.c * 0.75).clamp(0.02, 0.115), h: a.h }),
        on_light: from_lch(Lch { l: 0.2, c: 0.035 * vivid, h: a.h }),
    }
}

// Baking

/// Finished pixels, ready to copy to the screen. Colour is already multiplied by alpha.
pub struct Baked {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// Room around a baked cover for its shadow, in pixels at 100% scale.
pub const COVER_MARGIN: f32 = 18.0;

/// A cover with rounded corners, a hairline of light along its edge, and a soft shadow.
pub fn bake_cover(src: &RgbImage, w: u32, h: u32, scale_factor: f32) -> Option<Baked> {
    let im = fill(src, w, h, 0.3)?;
    let m = (COVER_MARGIN * scale_factor).round() as u32;
    let r = 9.0 * scale_factor;
    let (tw, th) = (w + 2 * m, h + 2 * m);
    let mut out = vec![0u8; (tw * th * 4) as usize];
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    let (cx, cy) = (tw as f32 / 2.0, th as f32 / 2.0);
    let drop = 5.0 * scale_factor;
    let edge = |x: f32, y: f32, oy: f32| {
        let (qx, qy) = ((x - cx).abs() - (hw - r), (y - cy - oy).abs() - (hh - r));
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    };
    let raw = im.as_raw();
    for y in 0..th {
        let inner_y = y >= m + r as u32 + 1 && y < m + h - r as u32 - 1;
        for x in 0..tw {
            let i = ((y * tw + x) * 4) as usize;
            let inside = x > m + 1 && x < m + w - 2;
            // Most pixels are plain picture: skip the corner maths for them.
            if inner_y && inside {
                let s = (((y - m) * w + x - m) * 3) as usize;
                out[i..i + 3].copy_from_slice(&raw[s..s + 3]);
                out[i + 3] = 255;
                continue;
            }
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = edge(fx, fy, 0.0);
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let shade = (1.0 - (edge(fx, fy, drop) + m as f32 * 0.35) / (m as f32 * 1.15)).clamp(0.0, 1.0);
            let shadow = shade * shade * 0.5 * (1.0 - cover);
            if cover > 0.0 {
                let sx = x.saturating_sub(m).min(w - 1);
                let sy = y.saturating_sub(m).min(h - 1);
                let s = ((sy * w + sx) * 3) as usize;
                let rim = if d > -1.2 * scale_factor { 0.10 } else { 0.0 };
                for k in 0..3 {
                    out[i + k] = ((raw[s + k] as f32 * (1.0 - rim) + 255.0 * rim) * cover) as u8;
                }
            }
            out[i + 3] = ((cover + shadow) * 255.0).min(255.0) as u8;
        }
    }
    Some(Baked { w: tw, h: th, rgba: out })
}

/// Tiny fixed pattern that hides the steps a slow gradient shows on an 8-bit screen.
fn dither(x: u32, y: u32) -> f32 {
    const B: [u8; 64] = [
        0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22, 3, 35,
        11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
    ];
    (B[((y % 8) * 8 + x % 8) as usize] as f32 + 0.5) / 64.0 - 0.5
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The lit panel across the top: the game's art falling off into the floor colour,
/// darker on the left where the text goes.
pub fn bake_hero(src: &RgbImage, w: u32, h: u32, floor: [u8; 3], light: [u8; 3]) -> Option<Baked> {
    // Tall art (a cover standing in for a missing hero) is blurred into pure light.
    let tall = src.height() as f32 > src.width() as f32 * 0.8;
    let im = if tall { fill(&fill(src, 24, 14, 0.4)?, w, h, 0.5)? } else { fill(src, w, h, 0.32)? };
    let raw = im.as_raw();
    let mut out = vec![0u8; (w * h * 4) as usize];
    // Words go in the lower left. The brighter the art is there, the more it's dimmed.
    let (mut sum, mut n) = (0f32, 0f32);
    for y in (h * 2 / 5..h * 9 / 10).step_by(9) {
        for x in (0..w * 2 / 5).step_by(9) {
            let i = (y * w + x) as usize * 3;
            sum += 0.3 * raw[i] as f32 + 0.59 * raw[i + 1] as f32 + 0.11 * raw[i + 2] as f32;
            n += 1.0;
        }
    }
    let shade = 0.6 + 0.28 * smooth(45.0, 150.0, sum / n.max(1.0));
    let columns: Vec<f32> = (0..w).map(|x| shade * (1.0 - smooth(0.0, 0.62, x as f32 / w as f32))).collect();
    let f = floor.map(|c| c as f32);
    let l = light.map(|c| c as f32);
    for y in 0..h {
        let v = y as f32 / h as f32;
        let down = smooth(0.34, 0.985, v);
        // Light spilling out from under the panel, strongest where the art ends.
        let spill = 0.085 * smooth(0.25, 0.7, v) * (1.0 - smooth(0.7, 1.0, v));
        let top = 0.42 * (1.0 - smooth(0.0, 0.16, v));
        for x in 0..w {
            let i = (y * w + x) as usize;
            let keep = (1.0 - down) * (1.0 - columns[x as usize]) * (1.0 - top);
            let n = dither(x, y);
            for k in 0..3 {
                let c = raw[i * 3 + k] as f32 * keep + f[k] * (1.0 - keep) + (l[k] - f[k]) * spill;
                out[i * 4 + k] = (c + n).round().clamp(0.0, 255.0) as u8;
            }
            out[i * 4 + 3] = 255;
        }
    }
    Some(Baked { w, h, rgba: out })
}

/// Art for a game nobody has a picture of: light in its own colour.
pub fn blank_hero(accent: [u8; 3]) -> RgbImage {
    let a = to_lch(accent);
    let lit = from_lch(Lch { l: 0.55, c: a.c.max(0.05), h: a.h });
    let dim = from_lch(Lch { l: 0.28, c: a.c.max(0.03) * 0.6, h: (a.h + 40.0) % 360.0 });
    RgbImage::from_fn(96, 40, |x, y| {
        let d = ((x as f32 / 96.0 - 0.72).powi(2) + (y as f32 / 40.0 - 0.2).powi(2)).sqrt();
        let t = smooth(0.0, 0.75, d);
        image::Rgb(std::array::from_fn(|k| (lit[k] as f32 * (1.0 - t) + dim[k] as f32 * t) as u8))
    })
}

pub fn png(b: &Baked) -> std::io::Result<Vec<u8>> {
    let mut o = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut o, &b.rgba, b.w, b.h, image::ColorType::Rgba8, image::ImageFormat::Png).map_err(std::io::Error::other)?;
    Ok(o.into_inner())
}

pub fn load_logo(id: i64, w: u32, h: u32) -> Option<Baked> {
    let src = image::load_from_memory(&std::fs::read(logo(id)).ok()?).ok()?.into_rgba8();
    let im = fit_rgba(&src, w.min(src.width()), h)?;
    let (w, h) = im.dimensions();
    let mut rgba = im.into_raw();
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
    Some(Baked { w, h, rgba })
}

/// How bright a logo is on average, 0 to 1. Black logos need a different treatment on a dark panel.
pub fn logo_brightness(b: &Baked) -> f32 {
    let (mut s, mut n) = (0f64, 0f64);
    for p in b.rgba.chunks_exact(4) {
        s += (p[0] as f64 * 0.2126 + p[1] as f64 * 0.7152 + p[2] as f64 * 0.0722) / 255.0;
        n += p[3] as f64 / 255.0;
    }
    if n < 1.0 { 1.0 } else { (s / n) as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(c: [u8; 3]) -> RgbImage {
        RgbImage::from_pixel(60, 90, image::Rgb(c))
    }
    fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
        let y = |c: [u8; 3]| 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
        let (a, b) = (y(a), y(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn colour_conversion_round_trips() {
        for c in [[255, 0, 0], [12, 200, 90], [128, 128, 128], [0, 0, 0], [250, 240, 230]] {
            let b = from_lch(to_lch(c));
            assert!(c.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1), "{c:?} {b:?}");
        }
    }

    #[test]
    fn a_small_vivid_area_beats_a_large_grey_one() {
        let mut i = flat([90, 90, 92]);
        for y in 0..25 {
            for x in 0..60 {
                i.put_pixel(x, y, image::Rgb([220, 40, 30]));
            }
        }
        let d = dominant(&i);
        assert!(d[0] > 150 && d[1] < 110, "{d:?}");
        let g = dominant(&flat([200, 200, 200]));
        assert!(to_lch(g).c < 0.03);
    }

    #[test]
    fn text_stays_readable_whatever_the_art() {
        for hue in (0..360).step_by(15) {
            for c in [0.0, 0.05, 0.2, 0.3] {
                let a = from_lch(Lch { l: 0.6, c, h: hue as f32 });
                for black in [false, true] {
                    let t = tones(a, black);
                    assert!(contrast(t.light, t.on_light) > 9.0, "{hue} {c}");
                    assert!(contrast([245, 243, 239], t.floor) > 13.0);
                    assert!(contrast(t.light, t.raised) > 7.0);
                }
            }
        }
    }

    #[test]
    fn baked_covers_have_clear_corners_and_a_solid_middle() {
        let b = bake_cover(&flat([200, 10, 10]), 120, 180, 1.0).unwrap();
        assert_eq!((b.w, b.h), (156, 216));
        let at = |x: u32, y: u32| &b.rgba[((y * b.w + x) * 4) as usize..][..4];
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(78, 108), [200, 10, 10, 255]);
        assert!(at(18, 18)[3] < 160, "corner should be cut");
        assert!(b.rgba.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "must be premultiplied");
    }

    #[test]
    fn heroes_end_exactly_in_the_floor_colour() {
        let floor = [20, 22, 30];
        let b = bake_hero(&RgbImage::from_pixel(192, 62, image::Rgb([240, 240, 240])), 320, 160, floor, [200, 220, 255]).unwrap();
        let last = &b.rgba[(159 * 320 * 4) as usize..];
        assert!(last.chunks_exact(4).all(|p| p.iter().zip(floor).all(|(a, f)| a.abs_diff(f) <= 1)));
    }

    #[test]
    fn broken_pictures_are_refused_quietly() {
        assert!(decode(b"not a picture").is_none());
        assert!(load(Path::new(r"Q:\none.jpg")).is_none());
    }
}
