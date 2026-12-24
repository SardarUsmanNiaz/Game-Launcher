//! Drawing text and shapes into pictures: recap cards, and covers for games that have none.

use crate::art::{self, Lch};
use ab_glyph::{point, Font, FontRef, FontVec, PxScale, ScaleFont};
use image::{Rgb, RgbImage, RgbaImage};
use std::sync::OnceLock;

pub struct Fonts {
    pub title: FontRef<'static>,
    pub text: FontRef<'static>,
    pub strong: FontRef<'static>,
}

pub fn fonts() -> &'static Fonts {
    static F: OnceLock<Fonts> = OnceLock::new();
    F.get_or_init(|| {
        let f = |b: &'static [u8]| FontRef::try_from_slice(b).expect("the built-in font is valid");
        Fonts {
            title: f(include_bytes!("../../../assets/fonts/MonaSansDisplayExpanded-ExtraBold.ttf")),
            text: f(include_bytes!("../../../assets/fonts/MonaSans-Regular.ttf")),
            strong: f(include_bytes!("../../../assets/fonts/MonaSans-SemiBold.ttf")),
        }
    })
}

/// Windows fonts for scripts ours doesn't cover, opened only when a title needs them.
fn fallback(c: char) -> Option<&'static FontVec> {
    static F: OnceLock<Vec<OnceLock<Option<FontVec>>>> = OnceLock::new();
    const FILES: [&str; 6] = ["segoeuib.ttf", "YuGothB.ttc", "msyhbd.ttc", "malgunbd.ttf", "LeelaUIb.ttf", "seguisym.ttf"];
    let all = F.get_or_init(|| FILES.iter().map(|_| OnceLock::new()).collect());
    let dir = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
    all.iter().zip(FILES).find_map(|(slot, file)| {
        slot.get_or_init(|| FontVec::try_from_vec_and_index(std::fs::read(dir.join(file)).ok()?, 0).ok()).as_ref().filter(|f| f.glyph_id(c).0 != 0)
    })
}

pub struct Page {
    pub img: RgbImage,
}

fn blend(p: &mut Rgb<u8>, c: [u8; 3], a: f32) {
    for k in 0..3 {
        p.0[k] = (p.0[k] as f32 + (c[k] as f32 - p.0[k] as f32) * a) as u8;
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (dx, dy) = ((x - w / 2.0).abs() - (w / 2.0 - r), (y - h / 2.0).abs() - (h / 2.0 - r));
    (0.5 - (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r)).clamp(0.0, 1.0)
}

impl Page {
    fn glyph<F: Font>(&mut self, f: &F, c: char, size: f32, x: f32, y: f32, color: [u8; 3], alpha: f32) {
        let sf = f.as_scaled(PxScale::from(size));
        let Some(o) = f.outline_glyph(f.glyph_id(c).with_scale_and_position(size, point(x, y + sf.ascent()))) else { return };
        let b = o.px_bounds();
        o.draw(|gx, gy, v| {
            let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
            if px >= 0 && py >= 0 && (px as u32) < self.img.width() && (py as u32) < self.img.height() {
                blend(self.img.get_pixel_mut(px as u32, py as u32), color, v.min(1.0) * alpha);
            }
        });
    }

    /// Draws one line with its top at `y`. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, f: &FontRef, size: f32, x: f32, y: f32, color: [u8; 3], alpha: f32, s: &str) -> f32 {
        let mut at = x;
        each(f, size, s, |c, dx, other| {
            match other {
                Some(o) => self.glyph(o, c, size, x + dx, y, color, alpha),
                None => self.glyph(f, c, size, x + dx, y, color, alpha),
            }
            at = x + dx;
        });
        at = x + width(f, size, s).max(at - x);
        at - x
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: [u8; 3], alpha: f32) {
        let r = r.min(w / 2.0).min(h / 2.0);
        for py in y.max(0.0) as u32..((y + h).ceil() as u32).min(self.img.height()) {
            for px in x.max(0.0) as u32..((x + w).ceil() as u32).min(self.img.width()) {
                let a = rounded(px as f32 + 0.5 - x, py as f32 + 0.5 - y, w, h, r);
                blend(self.img.get_pixel_mut(px, py), color, a * alpha);
            }
        }
    }

    pub fn picture(&mut self, im: &RgbImage, x: u32, y: u32, r: f32) {
        let (w, h) = (im.width() as f32, im.height() as f32);
        for (px, py, c) in im.enumerate_pixels() {
            if let Some(p) = self.img.get_pixel_mut_checked(x + px, y + py) {
                blend(p, c.0, rounded(px as f32 + 0.5, py as f32 + 0.5, w, h, r));
            }
        }
    }
}

/// Walks a line letter by letter: position, and the stand-in font when ours lacks the letter.
fn each(f: &FontRef, size: f32, s: &str, mut go: impl FnMut(char, f32, Option<&'static FontVec>)) -> f32 {
    let sf = f.as_scaled(PxScale::from(size));
    let (mut at, mut last) = (0.0, None);
    for c in s.chars() {
        let id = f.glyph_id(c);
        let other = if id.0 == 0 { fallback(c) } else { None };
        if let Some(o) = other {
            go(c, at, Some(o));
            at += o.as_scaled(PxScale::from(size)).h_advance(o.glyph_id(c));
            last = None;
            continue;
        }
        if let Some(l) = last {
            at += sf.kern(l, id);
        }
        go(c, at, None);
        at += sf.h_advance(id);
        last = Some(id);
    }
    at
}

pub fn width(f: &FontRef, size: f32, s: &str) -> f32 {
    each(f, size, s, |_, _, _| {})
}

/// Cut a name to fit, ending in an ellipsis.
pub fn fit(f: &FontRef, size: f32, s: &str, max: f32) -> String {
    if width(f, size, s) <= max {
        return s.into();
    }
    let mut t: String = s.into();
    while t.pop().is_some() {
        let c = format!("{}…", t.trim_end());
        if width(f, size, &c) <= max {
            return c;
        }
    }
    String::new()
}

/// Break a title into lines no wider than `max`.
fn wrap(f: &FontRef, size: f32, s: &str, max: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for w in s.split_whitespace() {
        match lines.last_mut() {
            Some(l) if width(f, size, &format!("{l} {w}")) <= max => {
                l.push(' ');
                l.push_str(w);
            }
            _ => lines.push(w.to_string()),
        }
    }
    lines
}

/// A cover for a game nobody has a picture of: its name in lights, over its own colour.
pub fn title_cover(name: &str, accent: [u8; 3], icon: Option<&RgbaImage>) -> RgbImage {
    let (w, h) = (600u32, 900u32);
    let a = art::to_lch(accent);
    let c = a.c.clamp(0.035, 0.15);
    let lit = art::from_lch(Lch { l: 0.56, c, h: a.h });
    let low = art::from_lch(Lch { l: 0.22, c: c * 0.55, h: a.h });
    let mut p = Page { img: RgbImage::from_fn(w, h, |x, y| {
        // One lamp above the top edge, falling off down the card.
        let (dx, dy) = ((x as f32 / w as f32 - 0.32) * 0.9, y as f32 / h as f32 + 0.12);
        let t = (1.0 - (dx * dx + dy * dy).sqrt() / 1.08).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        Rgb(std::array::from_fn(|k| (low[k] as f32 + (lit[k] as f32 - low[k] as f32) * t + ((x * 7 + y * 13) % 5) as f32 * 0.25 - 0.5).clamp(0.0, 255.0) as u8))
    }) };
    let f = &fonts().title;
    let max = w as f32 - 96.0;
    // The biggest size at which every word fits and the title stays within five lines.
    let mut size = 124.0;
    let mut lines = wrap(f, size, name, max);
    while size > 34.0 && (lines.len() > 5 || lines.iter().any(|l| width(f, size, l) > max)) {
        size -= 5.0;
        lines = wrap(f, size, name, max);
    }
    lines.truncate(6);
    let step = size * 1.02;
    let mut y = h as f32 - 60.0 - step * lines.len() as f32;
    if let Some(i) = icon.and_then(|i| art::fit_rgba(i, 132, 132)) {
        let (ix, iy) = (48, 52);
        for (px, py, c) in i.enumerate_pixels() {
            blend(p.img.get_pixel_mut(ix + px, iy + py), [c[0], c[1], c[2]], c[3] as f32 / 255.0);
        }
    }
    for l in &lines {
        p.text(f, size, 48.0, y, [246, 244, 240], 1.0, &fit(f, size, l, max));
        y += step;
    }
    p.img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_and_foreign_titles_fit_on_a_cover() {
        let f = &fonts().title;
        for n in ["Go", "The Extraordinarily Longwinded Adventures of Somebody Important: Definitive Edition", "Supercalifragilisticexpialidocious", "東京幻都", "ПРИВЕТ мир", ""] {
            let c = title_cover(n, [90, 120, 200], None);
            assert_eq!(c.dimensions(), (600, 900));
        }
        let cut = fit(f, 40.0, "A name that is far too long to fit", 200.0);
        assert!(cut.ends_with('…') && width(f, 40.0, &cut) <= 200.0);
        assert!(width(f, 40.0, "東京") > 40.0, "foreign letters have a width too");
    }
}
