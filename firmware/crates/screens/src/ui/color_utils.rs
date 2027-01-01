use pm_ui::slint::{Image, Rgba8Pixel, SharedPixelBuffer};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HsvColor {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}
pub fn rgb_to_hsv(rgb: u32) -> HsvColor {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let cmax = r.max(g.max(b));
    let cmin = r.min(g.min(b));
    let diff = cmax - cmin;
    let h = if diff == 0.0 {
        0.0
    } else if cmax == r {
        (60.0 * ((g - b) / diff) + 360.0) % 360.0
    } else if cmax == g {
        (60.0 * ((b - r) / diff) + 120.0) % 360.0
    } else {
        (60.0 * ((r - g) / diff) + 240.0) % 360.0
    };
    HsvColor { h, s: if cmax == 0.0 { 0.0 } else { (diff / cmax) * 100.0 }, v: cmax * 100.0 }
}
/// The colour of a hue sextant: `sector` is the hue in units of 60 degrees.
fn sextant(sector: f32, c: f32, x: f32) -> (f32, f32, f32) {
    match sector {
        s if (0.0..1.0).contains(&s) => (c, x, 0.0),
        s if (1.0..2.0).contains(&s) => (x, c, 0.0),
        s if (2.0..3.0).contains(&s) => (0.0, c, x),
        s if (3.0..4.0).contains(&s) => (0.0, x, c),
        s if (4.0..5.0).contains(&s) => (x, 0.0, c),
        s if (5.0..=6.0).contains(&s) => (c, 0.0, x),
        _ => (0.0, 0.0, 0.0),
    }
}
/// `h` in degrees, `s` and `v` in percent.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let c = (v / 100.0) * (s / 100.0);
    let sector = (h / 60.0) % 6.0;
    let x = c * (1.0 - (sector % 2.0 - 1.0).abs());
    let m = (v / 100.0) - c;
    let (r, g, b) = sextant(sector, c, x);
    let byte = |f: f32| ((f + m) * 255.0) as u8 as u32;
    byte(r) << 16 | byte(g) << 8 | byte(b)
}
fn hsv_to_rgb_pixel(h: f32, s: f32, v: f32) -> Rgba8Pixel {
    let c = v * s;
    let sector = h / 60.0;
    let x = c * (1.0 - (sector % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = sextant(sector, c, x);
    let byte = |f: f32| ((f + m) * 255.0).clamp(0.0, 255.0) as u8;
    Rgba8Pixel::new(byte(r), byte(g), byte(b), 255)
}

/// The rounded colour track behind the hue (mode 0), saturation (1) and
/// lightness (2, from 40%) sliders.
pub fn generate_color_slider_track(width: f32, height: f32, mode: i32, hue: f32, sat: f32, lit: f32) -> Image {
    let w = (libm::ceilf(width) as i32).max(1);
    let h = (libm::ceilf(height) as i32).max(1);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
    let data = buffer.make_mut_slice();
    let rad = h as f32 / 2.0;
    let right = w as f32 - rad;
    let last = if w > 1 { (w - 1) as f32 } else { 1.0 };
    // The colour depends on x only, so each column is computed once.
    for x in 0..w {
        let xf = x as f32;
        let t = xf / last;
        let color = match mode {
            0 => hsv_to_rgb_pixel(t * 360.0, sat / 100.0, lit / 100.0),
            1 => hsv_to_rgb_pixel(hue, t, lit / 100.0),
            _ => hsv_to_rgb_pixel(hue, sat / 100.0, 0.4 + 0.6 * t),
        };
        let dx = if xf < rad {
            Some(xf - rad)
        } else if xf > right {
            Some(xf - right)
        } else {
            None
        };
        for y in 0..h {
            let dy = y as f32 - rad;
            let outside = dx.is_some_and(|dx| dx * dx + dy * dy > rad * rad);
            data[(y * w + x) as usize] = if outside { Rgba8Pixel::new(0, 0, 0, 0) } else { color };
        }
    }
    Image::from_rgba8(buffer)
}
