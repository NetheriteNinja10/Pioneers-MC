//! The window background: flat panels, or a picture or GIF behind them.
//!
//! Memory: only one window-sized RGB buffer is kept. A still picture is decoded,
//! scaled into it and dropped; a GIF is streamed from disk frame by frame.

use super::theme::*;
use anyhow::{bail, Context, Result};
use fltk::enums::{ColorDepth, Event};
use fltk::image::{BmpImage, JpegImage, PngImage, RgbImage};
use fltk::prelude::*;
use fltk::widget::Widget;
use fltk::{app, draw};
use std::cell::RefCell;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// x, y, width, height.
pub type Rect = (i32, i32, i32, i32);

const MAX_STILL_PIXELS: usize = 50_000_000;
const MAX_GIF_PIXELS: usize = 8_000_000;
pub const ICON_SIDE: usize = 128;

struct Pixels {
    data: Vec<u8>,
    w: usize,
    h: usize,
    depth: usize,
}

impl Pixels {
    fn at(&self, x: usize, y: usize) -> [u32; 4] {
        let i = (y * self.w + x) * self.depth;
        let p = &self.data[i..i + self.depth];
        match self.depth {
            1 => [p[0] as u32, p[0] as u32, p[0] as u32, 255],
            2 => [p[0] as u32, p[0] as u32, p[0] as u32, p[1] as u32],
            3 => [p[0] as u32, p[1] as u32, p[2] as u32, 255],
            _ => [p[0] as u32, p[1] as u32, p[2] as u32, p[3] as u32],
        }
    }
}

fn magic(path: &Path) -> Result<[u8; 12]> {
    let mut head = [0u8; 12];
    let mut f = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let _ = f.read(&mut head)?;
    Ok(head)
}

fn is_gif(head: &[u8]) -> bool {
    head.starts_with(b"GIF8")
}

fn from_fltk<I: ImageExt>(img: I) -> Result<Pixels> {
    let (w, h) = (img.data_w().max(0) as usize, img.data_h().max(0) as usize);
    let depth = img.depth() as usize;
    if w == 0 || h == 0 || !(1..=4).contains(&depth) {
        bail!("the image could not be read");
    }
    if w * h > MAX_STILL_PIXELS {
        bail!("the image is too large (over 50 megapixels)");
    }
    let data = img.to_rgb_data();
    if data.len() < w * h * depth {
        bail!("the image is truncated");
    }
    Ok(Pixels { data, w, h, depth })
}

/// PNG, JPEG, BMP or WebP.
fn load_still(path: &Path) -> Result<Pixels> {
    let head = magic(path)?;
    let bad = |_| anyhow::anyhow!("the image could not be read");
    if head.starts_with(b"\x89PNG") {
        from_fltk(PngImage::load(path).map_err(bad)?)
    } else if head.starts_with(b"\xff\xd8") {
        from_fltk(JpegImage::load(path).map_err(bad)?)
    } else if head.starts_with(b"BM") {
        from_fltk(BmpImage::load(path).map_err(bad)?)
    } else if head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
        let mut d = image_webp::WebPDecoder::new(BufReader::new(File::open(path)?))?;
        let (w, h) = d.dimensions();
        let (w, h) = (w as usize, h as usize);
        if w * h > MAX_STILL_PIXELS {
            bail!("the image is too large (over 50 megapixels)");
        }
        let depth = if d.has_alpha() { 4 } else { 3 };
        let mut data = vec![0; d.output_buffer_size().context("the image is too large")?];
        d.read_image(&mut data)?;
        Ok(Pixels { data, w, h, depth })
    } else {
        bail!("use a PNG, JPEG, BMP, WebP or GIF file")
    }
}

type Gif = gif::Decoder<BufReader<File>>;

fn open_gif(path: &Path) -> Result<Gif> {
    let mut o = gif::DecodeOptions::new();
    o.set_color_output(gif::ColorOutput::RGBA);
    if let Some(limit) = std::num::NonZeroU64::new(MAX_GIF_PIXELS as u64 * 4) {
        o.set_memory_limit(gif::MemoryLimit::Bytes(limit));
    }
    Ok(o.read_info(BufReader::new(File::open(path)?))?)
}

struct Anim {
    path: PathBuf,
    decoder: Gif,
    canvas: Pixels,
    /// What to undo before drawing the next frame, and the pixels under it.
    dispose: Option<(gif::DisposalMethod, [usize; 4])>,
    saved: Vec<u8>,
    frames: usize,
}

impl Anim {
    fn open(path: &Path) -> Result<Anim> {
        let decoder = open_gif(path)?;
        let (w, h) = (decoder.width() as usize, decoder.height() as usize);
        if w == 0 || h == 0 || w * h > MAX_GIF_PIXELS {
            bail!("the GIF is too large (over 8 megapixels)");
        }
        let canvas = Pixels { data: vec![0; w * h * 4], w, h, depth: 4 };
        Ok(Anim { path: path.into(), decoder, canvas, dispose: None, saved: Vec::new(), frames: 0 })
    }

    /// Draws the next frame onto the canvas and returns how long to show it,
    /// or None when there is nothing to animate.
    fn step(&mut self) -> Result<Option<Duration>> {
        let width = self.canvas.w;
        if let Some((method, [x, y, w, h])) = self.dispose.take() {
            for row in 0..h {
                let start = ((y + row) * width + x) * 4;
                let target = &mut self.canvas.data[start..start + w * 4];
                match method {
                    gif::DisposalMethod::Background => target.fill(0),
                    gif::DisposalMethod::Previous => target.copy_from_slice(&self.saved[row * w * 4..(row + 1) * w * 4]),
                    _ => {}
                }
            }
        }
        let mut frame = self.decoder.read_next_frame()?;
        if frame.is_none() {
            if self.frames <= 1 {
                return Ok(None);
            }
            self.decoder = open_gif(&self.path)?;
            self.canvas.data.fill(0);
            self.frames = 0;
            frame = self.decoder.read_next_frame()?;
        }
        let Some(f) = frame else {
            return Ok(None);
        };
        let (x, y) = ((f.left as usize).min(width), (f.top as usize).min(self.canvas.h));
        let w = (f.width as usize).min(width - x);
        let h = (f.height as usize).min(self.canvas.h - y);
        if f.dispose == gif::DisposalMethod::Previous {
            self.saved.clear();
            for row in 0..h {
                let start = ((y + row) * width + x) * 4;
                self.saved.extend_from_slice(&self.canvas.data[start..start + w * 4]);
            }
        }
        for row in 0..h {
            for col in 0..w {
                let s = (row * f.width as usize + col) * 4;
                if f.buffer.get(s + 3).is_some_and(|a| *a != 0) {
                    let d = ((y + row) * width + x + col) * 4;
                    self.canvas.data[d..d + 4].copy_from_slice(&f.buffer[s..s + 4]);
                }
            }
        }
        self.dispose = Some((f.dispose, [x, y, w, h]));
        self.frames += 1;
        let ms = f.delay as u64 * 10;
        Ok(Some(Duration::from_millis(if ms < 20 { 100 } else { ms.max(40) })))
    }
}

/// Source coordinates that cover a `dw`x`dh` area: `samples` per output pixel.
fn cover(s: usize, d: usize, scale: f64, samples: usize) -> Vec<usize> {
    let offset = (s as f64 - d as f64 / scale) / 2.0;
    (0..d * samples).map(|i| (((i as f64 + 0.5) / samples as f64 / scale + offset).max(0.0) as usize).min(s - 1)).collect()
}

/// Scales `src` to fill `w`x`h` (cropping the overflow) over `under`, as RGBA
/// averages handed to `put`.
fn resample(src: &Pixels, w: usize, h: usize, samples: usize, mut put: impl FnMut(usize, [u32; 4])) {
    let scale = (w as f64 / src.w as f64).max(h as f64 / src.h as f64);
    let samples = if samples == 0 { ((1.0 / scale).ceil() as usize).clamp(1, 4) } else { samples };
    let (xs, ys) = (cover(src.w, w, scale, samples), cover(src.h, h, scale, samples));
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut alpha) = ([0u32; 3], 0u32);
            for sy in &ys[y * samples..(y + 1) * samples] {
                for sx in &xs[x * samples..(x + 1) * samples] {
                    let p = src.at(*sx, *sy);
                    for c in 0..3 {
                        sum[c] += p[c] * p[3];
                    }
                    alpha += p[3];
                }
            }
            let a = alpha.max(1);
            put(y * w + x, [sum[0] / a, sum[1] / a, sum[2] / a, alpha / (samples * samples) as u32]);
        }
    }
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.sum().to_be_bytes());
}

fn encode_png(side: usize, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    for row in rgba.chunks(side * 4) {
        z.write_all(&[0])?;
        z.write_all(row)?;
    }
    let mut header = Vec::new();
    header.extend_from_slice(&(side as u32).to_be_bytes());
    header.extend_from_slice(&(side as u32).to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    png_chunk(&mut out, b"IHDR", &header);
    png_chunk(&mut out, b"IDAT", &z.finish()?);
    png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

/// Any supported picture as a square PNG icon.
pub fn make_icon(path: &Path) -> Result<Vec<u8>> {
    let src = if is_gif(&magic(path)?) {
        let mut a = Anim::open(path)?;
        a.step()?;
        a.canvas
    } else {
        load_still(path)?
    };
    let mut rgba = vec![0u8; ICON_SIDE * ICON_SIDE * 4];
    resample(&src, ICON_SIDE, ICON_SIDE, 0, |i, p| {
        for c in 0..4 {
            rgba[i * 4 + c] = p[c] as u8;
        }
    });
    encode_png(ICON_SIDE, &rgba)
}

/// Whether a file can be used as the background.
pub fn check(path: &Path) -> Result<()> {
    if is_gif(&magic(path)?) {
        if Anim::open(path)?.step()?.is_none() {
            bail!("the GIF has no frames");
        }
    } else {
        load_still(path)?;
    }
    Ok(())
}

#[derive(Default)]
struct Scene {
    path: Option<PathBuf>,
    dim: u32,
    size: (usize, usize),
    panels: Vec<Rect>,
    /// Display scaling: the buffer has this many pixels per window unit.
    scale: f32,
    /// RGB, `drawn` pixels in size; empty without a picture.
    buffer: Vec<u8>,
    drawn: (usize, usize),
    anim: Option<Anim>,
    next: Option<Instant>,
    stale: bool,
}

impl Scene {
    fn factor(&self) -> f32 {
        if self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    /// A window length in screen pixels.
    fn pixels(&self, v: i32) -> usize {
        (v.max(0) as f32 * self.factor()).round() as usize
    }

    fn compose(&mut self, src: &Pixels, samples: usize) {
        let (w, h) = (self.pixels(self.size.0 as i32), self.pixels(self.size.1 as i32));
        self.buffer.resize(w * h * 3, 0);
        self.drawn = (w, h);
        let keep = 100 - self.dim;
        let dim: [u8; 256] = std::array::from_fn(|v| (v as u32 * keep / 100) as u8);
        let base = [BASE.0, BASE.1, BASE.2];
        if samples == 1 {
            self.nearest(src, w, h, &dim, base);
        } else {
            let buffer = &mut self.buffer;
            resample(src, w, h, samples, |i, p| {
                for c in 0..3 {
                    let v = (p[c] * p[3] + base[c] as u32 * (255 - p[3])) / 255;
                    buffer[i * 3 + c] = dim[v as usize];
                }
            });
        }
        let panel =
            [PANEL.0, PANEL.1, PANEL.2].map(|p| -> [u8; 256] { std::array::from_fn(|v| ((v as u32 * 2 + p as u32 * 3) / 5) as u8) });
        for (px, py, pw, ph) in self.panels.clone() {
            let (left, right) = (self.pixels(px).min(w), self.pixels(px + pw).min(w));
            for y in self.pixels(py)..self.pixels(py + ph).min(h) {
                for rgb in self.buffer[(y * w + left) * 3..(y * w + right.max(left)) * 3].as_chunks_mut::<3>().0 {
                    for c in 0..3 {
                        rgb[c] = panel[c][rgb[c] as usize];
                    }
                }
            }
        }
    }

    /// The cheap scaler for animation frames (RGBA with all-or-nothing alpha).
    fn nearest(&mut self, src: &Pixels, w: usize, h: usize, dim: &[u8; 256], base: [u8; 3]) {
        let scale = (w as f64 / src.w as f64).max(h as f64 / src.h as f64);
        let (xs, ys) = (cover(src.w, w, scale, 1), cover(src.h, h, scale, 1));
        for y in 0..h {
            // Enlarging repeats rows: copy instead of computing them again.
            if y > 0 && ys[y] == ys[y - 1] {
                self.buffer.copy_within((y - 1) * w * 3..y * w * 3, y * w * 3);
                continue;
            }
            let row = &src.data[ys[y] * src.w * src.depth..(ys[y] + 1) * src.w * src.depth];
            for (out, x) in self.buffer[y * w * 3..(y + 1) * w * 3].as_chunks_mut::<3>().0.iter_mut().zip(&xs) {
                let p = &row[x * src.depth..x * src.depth + src.depth];
                let rgb = if p[3] == 0 { &base[..] } else { &p[..3] };
                for c in 0..3 {
                    out[c] = dim[rgb[c] as usize];
                }
            }
        }
    }

    fn rebuild(&mut self) -> Result<()> {
        let Some(path) = self.path.clone() else {
            self.buffer = Vec::new();
            return Ok(());
        };
        if self.size.0 == 0 || self.size.1 == 0 {
            return Ok(());
        }
        if self.anim.is_none() && is_gif(&magic(&path)?) {
            let mut a = Anim::open(&path)?;
            self.next = a.step()?.map(|d| Instant::now() + d);
            self.anim = Some(a);
        }
        match self.anim.take() {
            Some(a) => {
                self.compose(&a.canvas, 1);
                self.anim = Some(a);
            }
            None => self.compose(&load_still(&path)?, 0),
        }
        Ok(())
    }

    fn advance(&mut self) -> Result<()> {
        if let Some(mut a) = self.anim.take() {
            let delay = a.step()?;
            self.next = delay.map(|d| Instant::now() + d);
            if delay.is_some() {
                self.compose(&a.canvas, 1);
            }
            self.anim = Some(a);
        }
        Ok(())
    }

    fn clear(&mut self) {
        self.path = None;
        self.anim = None;
        self.next = None;
        self.buffer = Vec::new();
    }
}

#[derive(Clone)]
pub struct Background {
    pub w: Widget,
    scene: Rc<RefCell<Scene>>,
}

impl Background {
    pub fn new() -> Background {
        let scene = Rc::new(RefCell::new(Scene::default()));
        let mut w = Widget::default();
        let s = scene.clone();
        w.draw(move |w| {
            let s = s.borrow();
            let current = !s.buffer.is_empty() && s.drawn == (s.pixels(s.size.0 as i32), s.pixels(s.size.1 as i32));
            if !current {
                draw::draw_rect_fill(w.x(), w.y(), w.w(), w.h(), rgb(BASE));
            }
            if s.buffer.is_empty() {
                for &(x, y, pw, ph) in &s.panels {
                    draw::draw_rect_fill(x, y, pw, ph, rgb(PANEL));
                }
            } else {
                let (pw, ph) = (s.drawn.0 as i32, s.drawn.1 as i32);
                if (s.factor() - 1.0).abs() < 0.01 {
                    let _ = draw::draw_image(&s.buffer, w.x(), w.y(), pw, ph, ColorDepth::Rgb8);
                } else if let Ok(mut sharp) = RgbImage::new(&s.buffer, pw, ph, ColorDepth::Rgb8) {
                    // Drawn at the screen's own resolution on scaled displays.
                    let (lw, lh) = ((pw as f32 / s.factor()).round() as i32, (ph as f32 / s.factor()).round() as i32);
                    sharp.scale(lw, lh, false, true);
                    sharp.draw(w.x(), w.y(), lw, lh);
                }
            }
        });
        // Clicking the background takes the focus away from text boxes.
        w.handle(|_, ev| ev == Event::Push);
        Background { w, scene }
    }

    pub fn set_source(&self, path: Option<PathBuf>, dim: u8) {
        let mut s = self.scene.borrow_mut();
        s.clear();
        s.path = path.filter(|p| p.is_file());
        s.dim = dim.min(90) as u32;
        s.stale = true;
    }

    pub fn set_layout(&self, w: i32, h: i32, panels: Vec<Rect>) {
        let mut s = self.scene.borrow_mut();
        let size = (w.max(0) as usize, h.max(0) as usize);
        if s.size != size || s.panels != panels {
            s.size = size;
            s.panels = panels;
            s.stale = true;
        }
    }

    /// Rebuilds or animates as needed. Returns the seconds until the next frame.
    pub fn tick(&self, animate: bool, scale: f32) -> Option<f64> {
        let mut s = self.scene.borrow_mut();
        if (scale - s.factor()).abs() > 0.01 {
            s.scale = scale;
            s.stale = true;
        }
        let result = if s.stale {
            s.stale = false;
            app::redraw();
            s.rebuild()
        } else if animate && s.next.is_some_and(|t| Instant::now() + Duration::from_millis(5) >= t) {
            app::redraw();
            s.advance()
        } else {
            Ok(())
        };
        if let Err(e) = result {
            eprintln!("background: {e:#}");
            s.clear();
        }
        s.next.filter(|_| animate).map(|t| t.saturating_duration_since(Instant::now()).as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_gif(path: &Path, frames: &[[u8; 3]]) {
        let mut f = File::create(path).unwrap();
        let mut e = gif::Encoder::new(&mut f, 4, 2, &[]).unwrap();
        e.set_repeat(gif::Repeat::Infinite).unwrap();
        for c in frames {
            let mut frame = gif::Frame::from_rgb(4, 2, &c.repeat(8));
            frame.delay = 5;
            e.write_frame(&frame).unwrap();
        }
    }

    #[test]
    fn gif_frames_loop_and_a_single_frame_stops() {
        let d = crate::testutil::temp("gif");
        write_gif(&d.join("two.gif"), &[[255, 0, 0], [0, 255, 0]]);
        let mut a = Anim::open(&d.join("two.gif")).unwrap();
        let mut seen = Vec::new();
        for _ in 0..4 {
            assert_eq!(a.step().unwrap(), Some(Duration::from_millis(50)));
            seen.push(a.canvas.at(0, 0)[0]);
        }
        assert!(seen[0] > 200 && seen[1] < 50 && seen[2] > 200 && seen[3] < 50, "{seen:?}");
        write_gif(&d.join("one.gif"), &[[9, 9, 9]]);
        let mut a = Anim::open(&d.join("one.gif")).unwrap();
        assert!(a.step().unwrap().is_some());
        assert!(a.step().unwrap().is_none());
        assert!(check(&d.join("one.gif")).is_ok());
    }

    #[test]
    fn composes_covering_dimmed_with_panels() {
        let src = Pixels { data: [200u8, 100, 0].repeat(4 * 4), w: 4, h: 4, depth: 3 };
        let mut s = Scene { size: (8, 4), dim: 50, panels: vec![(0, 0, 2, 4)], ..Scene::default() };
        s.compose(&src, 0);
        assert_eq!(s.buffer.len(), 8 * 4 * 3);
        assert_eq!(s.buffer[5 * 3..5 * 3 + 3], [100, 50, 0]);
        assert!(s.buffer[0] < 100 && s.buffer[2] > 0);
    }

    #[test]
    #[cfg_attr(target_os = "macos", ignore = "FLTK may only load PNGs on the main thread there")]
    fn icons_become_png_and_other_files_are_refused() {
        let d = crate::testutil::temp("icon");
        write_gif(&d.join("i.gif"), &[[0, 0, 255]]);
        let png = make_icon(&d.join("i.gif")).unwrap();
        std::fs::write(d.join("i.png"), &png).unwrap();
        let back = load_still(&d.join("i.png")).unwrap();
        assert_eq!((back.w, back.h), (ICON_SIDE, ICON_SIDE));
        assert!(back.at(3, 3)[2] > 200);
        std::fs::write(d.join("x.png"), "not an image").unwrap();
        assert!(check(&d.join("x.png")).is_err());
    }
}
