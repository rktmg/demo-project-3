//! A CPU pixel buffer: premultiplied `0xAARRGGBB` (this is also the native layout of X11 ZPixmap depth-24/32,
//! Win32 32-bpp DIBs and macOS `kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little`).

use crate::geometry::{mul255, IRect};

#[derive(Clone, Debug)]
pub struct Pixmap {
    width: u32,
    height: u32,
    data: Vec<u32>,
}

impl Pixmap {
    pub fn new(width: u32, height: u32) -> Self {
        Pixmap {
            width,
            height,
            data: vec![0; (width as usize) * (height as usize)],
        }
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn bounds(&self) -> IRect {
        IRect::new(0, 0, self.width as i32, self.height as i32)
    }
    pub fn pixels(&self) -> &[u32] {
        &self.data
    }
    pub fn pixels_mut(&mut self) -> &mut [u32] {
        &mut self.data
    }
    /// Resize (contents become transparent). Reuses the allocation when it is large enough.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        let n = (width as usize) * (height as usize);
        self.data.clear();
        self.data.resize(n, 0);
    }
    pub fn clear(&mut self) {
        self.data.fill(0);
    }
    pub fn get(&self, x: u32, y: u32) -> u32 {
        self.data[(y * self.width + x) as usize]
    }
    /// Row slice.
    pub fn row_mut(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let w = self.width as usize;
        let base = y as usize * w;
        &mut self.data[base + x0 as usize..base + x1 as usize]
    }
    /// Straight RGBA bytes (un-premultiplied), row-major, for image files.
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.data.len() * 4);
        for &p in &self.data {
            let a = p >> 24;
            let (mut r, mut g, mut b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
            if a != 0 && a != 255 {
                r = (r * 255 + a / 2) / a;
                g = (g * 255 + a / 2) / a;
                b = (b * 255 + a / 2) / a;
            }
            out.extend_from_slice(&[
                r.min(255) as u8,
                g.min(255) as u8,
                b.min(255) as u8,
                a as u8,
            ]);
        }
        out
    }
}

/// Premultiplied source-over for one pixel.
#[inline(always)]
pub fn over(dst: u32, src: u32) -> u32 {
    let sa = src >> 24;
    if sa == 255 {
        return src;
    }
    if sa == 0 {
        return dst;
    }
    let inv = 255 - sa;
    let ch = |shift: u32| -> u32 {
        let s = (src >> shift) & 255;
        let d = (dst >> shift) & 255;
        (s + mul255(d, inv)).min(255) << shift
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}
