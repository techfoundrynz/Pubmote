//! The canvas of the Lua games: a picture the functions here draw into, which `game.show` puts on the display.
use crate::screens::game_api::{check, host, rectangle};
use pm_lua::{Args, Failure};
use pm_ui::slint::{Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

/// Width and height in pixels.
const SIDE: i32 = 240;
const NO_CANVAS: Failure = Failure::Message(c"The game has no canvas");

/// Games draw into the first picture while the display shows the second one.
pub(super) struct Canvas([SharedPixelBuffer<Rgb8Pixel>; 2]);

type Pixels<'a> = &'a mut [Rgb8Pixel];
type Point = (i32, i32);

fn with_pixels(draw: impl FnOnce(Pixels)) -> Result<usize, Failure> {
    host(|host| {
        draw(host.canvas.as_mut().ok_or(NO_CANVAS)?.0[0].make_mut_slice());
        Ok(0)
    })
}

/// The fraction is cut off. The limits keep all sums in 32 bits.
fn whole(args: &Args, arg: i32) -> Result<i32, Failure> {
    let value = args.number(arg)?;
    check(value.is_finite(), arg, c"invalid number")?;
    Ok((value as i32).clamp(-4000, 4000))
}
fn point(args: &Args, arg: i32) -> Result<Point, Failure> {
    Ok((whole(args, arg)?, whole(args, arg + 1)?))
}
fn option(args: &Args, arg: i32, default: i32) -> Result<i32, Failure> {
    if args.is_none_or_nil(arg) { Ok(default) } else { whole(args, arg) }
}
fn color(args: &Args, arg: i32) -> Result<Rgb8Pixel, Failure> {
    let value = args.integer(arg)?;
    check((0..=0xffffff).contains(&value), arg, c"out of range")?;
    let [_, r, g, b] = value.to_be_bytes();
    Ok(Rgb8Pixel { r, g, b })
}

fn fill_rect(out: Pixels, (x, y): Point, (w, h): Point, color: Rgb8Pixel) {
    let (left, right) = (x.max(0), (x + w).min(SIDE));
    if left < right {
        for row in y.max(0)..(y + h).min(SIDE) {
            out[(row * SIDE + left) as usize..(row * SIDE + right) as usize].fill(color);
        }
    }
}

pub(super) fn create(_: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        if host.drawing {
            return Err(Failure::Message(c"Create the canvas in init"));
        }
        let picture = || SharedPixelBuffer::new(SIDE as u32, SIDE as u32);
        host.canvas = Some(Canvas([picture(), picture()]));
        Ok(0)
    })
}

pub(super) fn show(args: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        host.check_drawing()?;
        let mut cmd = rectangle(args, 1)?;
        let Canvas(pictures) = host.canvas.as_mut().ok_or(NO_CANVAS)?;
        cmd.kind = 2;
        cmd.image = Image::from_rgb8(pictures[0].clone());
        pictures.swap(0, 1);
        host.frame.push(cmd);
        Ok(0)
    })
}

pub(super) fn fill(args: &mut Args) -> Result<usize, Failure> {
    let (place, size, color) = (point(args, 1)?, point(args, 3)?, color(args, 5)?);
    with_pixels(|out| fill_rect(out, place, size, color))
}

pub(super) fn line(args: &mut Args) -> Result<usize, Failure> {
    let ((x0, y0), (x1, y1), color) = (point(args, 1)?, point(args, 3)?, color(args, 5)?);
    let (dx, dy) = (x1 - x0, y1 - y0);
    let steps = dx.abs().max(dy.abs()).max(1);
    // Rounded, also below 0.
    let part = |d: i32, i: i32| (2 * d * i + steps).div_euclid(2 * steps);
    with_pixels(|out| {
        for i in 0..=steps {
            fill_rect(out, (x0 + part(dx, i), y0 + part(dy, i)), (1, 1), color);
        }
    })
}

pub(super) fn triangle(args: &mut Args) -> Result<usize, Failure> {
    let mut corners = [point(args, 1)?, point(args, 3)?, point(args, 5)?];
    let color = color(args, 7)?;
    corners.sort_by_key(|corner| corner.1);
    let [a, b, c] = corners;
    let edge = |from: Point, to: Point, y: i32| from.0 + (to.0 - from.0) * (y - from.1) / (to.1 - from.1).max(1);
    with_pixels(|out| {
        for y in a.1.max(0)..=c.1.min(SIDE - 1) {
            let long = edge(a, c, y);
            let short = if y < b.1 { edge(a, b, y) } else { edge(b, c, y) };
            fill_rect(out, (long.min(short), y), ((long - short).abs() + 1, 1), color);
        }
    })
}

pub(super) fn ellipse(args: &mut Args) -> Result<usize, Failure> {
    let ((x, y), (rx, ry), color) = (point(args, 1)?, point(args, 3)?, color(args, 5)?);
    check(rx >= 0 && ry >= 0, 3, c"negative size")?;
    with_pixels(|out| {
        for row in (y - ry).max(0)..=(y + ry).min(SIDE - 1) {
            let height = (row - y) as f32 / (ry as f32 + 0.5);
            let half = (libm::sqrtf(1.0 - height * height) * (rx as f32 + 0.5)) as i32;
            fill_rect(out, (x - half, row), (2 * half + 1, 1), color);
        }
    })
}

/// `picture(id, x, y, scale, color, from_x, from_y, width, height)`: a texture or a part of it.
pub(super) fn picture(args: &mut Args) -> Result<usize, Failure> {
    let id = args.integer(1)?;
    let texture = usize::try_from(id).ok().and_then(|id| host(|host| host.textures.get(id)?.to_rgba8()));
    let texture = texture.ok_or(Failure::Argument(1, c"no such texture"))?;
    let (tw, th) = (texture.width() as i32, texture.height() as i32);
    let ((x, y), scale) = (point(args, 2)?, option(args, 4, 1)?);
    check((1..=16).contains(&scale), 4, c"out of range")?;
    let tint = if args.is_none_or_nil(5) { None } else { Some(color(args, 5)?) };
    let (left, top) = (option(args, 6, 0)?, option(args, 7, 0)?);
    let (w, h) = (option(args, 8, tw - left)?, option(args, 9, th - top)?);
    check(left >= 0 && top >= 0 && w >= 0 && h >= 0 && left + w <= tw && top + h <= th, 6, c"outside of the texture")?;
    let pixels: &[Rgba8Pixel] = texture.as_slice();
    with_pixels(|out| {
        for py in y.max(0)..(y + h * scale).min(SIDE) {
            let row = &pixels[((top + (py - y) / scale) * tw + left) as usize..][..w as usize];
            for px in x.max(0)..(x + w * scale).min(SIDE) {
                let Rgba8Pixel { r, g, b, a } = row[((px - x) / scale) as usize];
                if a >= 128 {
                    out[(py * SIDE + px) as usize] = tint.unwrap_or(Rgb8Pixel { r, g, b });
                }
            }
        }
    })
}
