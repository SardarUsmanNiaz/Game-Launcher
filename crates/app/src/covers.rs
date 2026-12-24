//! Prepares pictures on worker threads, so the window only ever copies finished pixels.

use crate::app;
use marquee_core::art::{self, Baked, Tones};
use marquee_core::db::Game;
use marquee_core::{draw, icon};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

pub fn pixels(b: &Baked) -> Pixels {
    SharedPixelBuffer::clone_from_slice(&b.rgba, b.w, b.h)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub id: i64,
    pub art: i64,
    /// Width of the picture itself in screen pixels.
    pub w: u32,
}

/// What's needed to make a picture without touching the library.
#[derive(Clone, Debug)]
pub struct Want {
    pub key: Key,
    pub scale: f32,
    pub name: String,
    pub accent: [u8; 3],
    pub exe: Option<PathBuf>,
}

impl Want {
    pub fn new(g: &Game, w: u32, scale: f32) -> Self {
        Self { key: Key { id: g.id, art: g.art, w }, scale, name: g.name.clone(), accent: accent(g), exe: g.exe_path() }
    }
}

pub fn accent(g: &Game) -> [u8; 3] {
    if g.accent == 0 { art::colour_for_name(&g.name) } else { art::unpack(g.accent) }
}

/// The stored cover, or one made from the game's name, colour and icon.
fn cover(w: &Want) -> image::RgbImage {
    art::load(&art::cover(w.key.id)).unwrap_or_else(|| {
        let i = w.exe.as_ref().and_then(|e| icon::extract(e, 128));
        draw::title_cover(&w.name, w.accent, i.as_ref())
    })
}

pub fn pixels_for(w: &Want) -> Option<Pixels> {
    art::bake_cover(&cover(w), w.key.w, w.key.w * 3 / 2, w.scale).map(|b| pixels(&b))
}

/// Small square-cornered picture for lists. Uses the phone-sized copy, which decodes in a millisecond.
pub fn thumb(g: &Game, w: u32) -> Pixels {
    let h = w * 3 / 2;
    let want = Want::new(g, w, 1.0);
    let im = art::load(&art::phone(g.id)).unwrap_or_else(|| cover(&want));
    let im = art::fill(&im, w, h, 0.3).unwrap_or_else(|| image::RgbImage::new(w, h));
    let mut p = Pixels::new(w, h);
    for (d, s) in p.make_mut_slice().iter_mut().zip(im.pixels()) {
        *d = Rgba8Pixel { r: s[0], g: s[1], b: s[2], a: 255 };
    }
    p
}

pub fn from_rgb(im: &image::RgbImage) -> Pixels {
    let mut p = Pixels::new(im.width(), im.height());
    for (d, s) in p.make_mut_slice().iter_mut().zip(im.pixels()) {
        *d = Rgba8Pixel { r: s[0], g: s[1], b: s[2], a: 255 };
    }
    p
}

pub struct Hero {
    pub id: i64,
    pub art: i64,
    pub size: (u32, u32),
    pub picture: Pixels,
    pub logo: Option<Pixels>,
    pub tones: Tones,
}

#[derive(Clone)]
pub struct HeroWant {
    pub id: i64,
    pub art: i64,
    pub accent: [u8; 3],
    pub size: (u32, u32),
    pub logo: (u32, u32),
    pub black: bool,
}

pub fn hero(w: &HeroWant) -> Option<Hero> {
    let tones = art::tones(w.accent, w.black);
    let src = art::load(&art::hero(w.id)).or_else(|| art::load(&art::cover(w.id))).unwrap_or_else(|| art::blank_hero(w.accent));
    let b = art::bake_hero(&src, w.size.0, w.size.1, tones.floor, tones.light)?;
    // A logo drawn for a white page would vanish here: the name is used instead.
    let logo = art::load_logo(w.id, w.logo.0, w.logo.1).filter(|l| art::logo_brightness(l) > 0.22);
    Some(Hero { id: w.id, art: w.art, size: w.size, picture: pixels(&b), logo: logo.map(|l| pixels(&l)), tones })
}

#[derive(Default)]
struct Queue {
    covers: Vec<Want>,
    busy: HashSet<Key>,
    hero: Option<HeroWant>,
}

/// The queue always holds exactly what's on screen now. Anything scrolled past is dropped unmade.
pub struct Workers {
    q: Arc<(Mutex<Queue>, Condvar)>,
}

impl Workers {
    pub fn start() -> Self {
        let q: Arc<(Mutex<Queue>, Condvar)> = Default::default();
        let n = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 4);
        for _ in 0..n {
            let q = q.clone();
            std::thread::spawn(move || loop {
                enum Task { Cover(Want), Hero(HeroWant) }
                let task = {
                    let mut g = q.0.lock().unwrap();
                    loop {
                        if let Some(h) = g.hero.take() {
                            break Task::Hero(h);
                        }
                        if let Some(w) = g.covers.pop() {
                            g.busy.insert(w.key);
                            break Task::Cover(w);
                        }
                        g = q.1.wait(g).unwrap();
                    }
                };
                match task {
                    Task::Hero(w) => {
                        if let Some(h) = hero(&w) {
                            app::post(move |a| a.hero_ready(h));
                        }
                    }
                    Task::Cover(w) => {
                        let b = pixels_for(&w);
                        let q = q.clone();
                        app::post(move |a| {
                            q.0.lock().unwrap().busy.remove(&w.key);
                            if let Some(b) = b {
                                a.cover_ready(w.key, b);
                            }
                        });
                    }
                }
            });
        }
        Self { q }
    }

    /// Replace the waiting list. The last entry is made first.
    pub fn want(&self, mut list: Vec<Want>) {
        let mut g = self.q.0.lock().unwrap();
        list.retain(|w| !g.busy.contains(&w.key));
        g.covers = list;
        drop(g);
        self.q.1.notify_all();
    }

    pub fn want_hero(&self, h: HeroWant) {
        self.q.0.lock().unwrap().hero = Some(h);
        self.q.1.notify_one();
    }
}

/// Finished covers, oldest dropped first.
#[derive(Default)]
pub struct Cache {
    map: HashMap<Key, Image>,
    order: VecDeque<Key>,
    pub room: usize,
}

impl Cache {
    pub fn get(&mut self, k: &Key) -> Option<Image> {
        let i = self.map.get(k)?.clone();
        if let Some(p) = self.order.iter().position(|x| x == k) {
            self.order.remove(p);
            self.order.push_back(*k);
        }
        Some(i)
    }
    pub fn put(&mut self, k: Key, p: Pixels) -> Image {
        let i = Image::from_rgba8_premultiplied(p);
        // An older picture of the same game is never needed again.
        if let Some(old) = self.order.iter().position(|x| x.id == k.id && x.w == k.w) {
            let o = self.order.remove(old).unwrap();
            self.map.remove(&o);
        }
        self.map.insert(k, i.clone());
        self.order.push_back(k);
        while self.order.len() > self.room.max(24) {
            if let Some(o) = self.order.pop_front() {
                self.map.remove(&o);
            }
        }
        i
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}
