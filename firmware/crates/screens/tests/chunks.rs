//! The chunk buffers and the page slides: every pixel reaches the panel once, at the right place.
use pm_drivers::panel::{LcdPanel, PanelConfig, PanelKind};
use pm_hal::{
    exec::block_on,
    fake::{
        self,
        lcd::{self, Completion, Op},
    },
    lcd_types::{Bus, Wires},
};
use pm_screens::display::{
    chunks::{ACCUMULATORS, ChunkBuffers, ChunkWriter, Pixel},
    page_cache::{PageOffset, compose_page_row, native_page_offset},
};
use pm_ui::slint::platform::software_renderer::{RenderingRotation, Rgb565BigEndianPixel};

const SIZE: usize = 466;
const LINES: usize = 14;
const PANEL: PanelConfig = PanelConfig {
    kind: PanelKind::Co5300,
    bus: Bus { clk: 1, cs: 2, wires: Wires::Quad { data: [3, 4, 5, 6] }, hz: 80_000_000 },
    reset: None,
    backlight: None,
    backlight_inverted: false,
    gap: (6, 0),
};

/// xorshift, so that a failing scene can be repeated.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n
    }
}
#[derive(Clone, Copy)]
struct Segment {
    y: usize,
    x0: usize,
    x1: usize,
}
/// Up to three even rectangles; each line has the union of them, like the renderer.
fn scene(number: usize, rng: &mut Rng) -> Vec<Segment> {
    let count = if number == 1 { 0 } else { 1 + rng.below(3) };
    let rects: Vec<[usize; 4]> = (0..count)
        .map(|_| {
            let (x0, y0) = (2 * rng.below(SIZE / 2), 2 * rng.below(SIZE / 2));
            let x1 = x0 + 2 + 2 * rng.below((SIZE - x0) / 2);
            let y1 = y0 + 2 + 2 * rng.below((SIZE - y0) / 2);
            match number {
                0 => [0, SIZE, 0, SIZE],
                2 => [2, 4, 0, SIZE],
                _ => [x0, x1, y0, y1],
            }
        })
        .collect();
    let mut segments = Vec::new();
    for y in 0..SIZE {
        let mut spans: Vec<(usize, usize)> =
            rects.iter().filter(|r| (r[2]..r[3]).contains(&y)).map(|r| (r[0], r[1])).collect();
        spans.sort();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (x0, x1) in spans {
            match merged.last_mut() {
                Some(last) if x0 <= last.1 => last.1 = last.1.max(x1),
                _ => merged.push((x0, x1)),
            }
        }
        segments.extend(merged.into_iter().map(|(x0, x1)| Segment { y, x0, x1 }));
    }
    segments
}
fn big_endian(value: u16) -> Pixel {
    Rgb565BigEndianPixel(value.to_be())
}
fn pixel(x: usize, y: usize, salt: usize) -> u16 {
    (x * 73 + y * 191 + salt * 17) as u16
}
/// Window and bytes of each transfer since the last call. The driver does not repeat a column or row
/// window that the panel still has, so `window` stays with the caller.
fn transfers(window: &mut [usize; 4]) -> Vec<([usize; 4], Vec<u8>)> {
    let mut out = Vec::new();
    for (_, op) in lcd::take_ops() {
        let pair = |p: &[u8]| (u16::from_be_bytes([p[0], p[1]]) as usize, u16::from_be_bytes([p[2], p[3]]) as usize);
        match op {
            Op::Write(header, p) if header[2] == 0x2A => (window[0], window[1]) = pair(&p),
            Op::Write(header, p) if header[2] == 0x2B => (window[2], window[3]) = pair(&p),
            Op::Color(_, data) => {
                // The panel adds its gap and takes inclusive ends.
                out.push(([window[0] - PANEL.gap.0, window[1] + 1 - PANEL.gap.0, window[2], window[3] + 1], data));
            }
            _ => {}
        }
    }
    out
}

/// The buffer in flight cannot be written: the bus owns it, and taking it early would panic. The
/// rest is checked here for each transfer.
#[test]
fn random_scenes_reach_the_panel_exactly_once() {
    let _g = fake::start();
    lcd::set_completion(Completion::OnWait);
    let mut panel = block_on(LcdPanel::start(&PANEL)).unwrap();
    let mut buffers = ChunkBuffers::new(SIZE, LINES).unwrap();
    let mut rng = Rng(20260927);
    let mut image = vec![0u16; SIZE * SIZE];
    let mut writes = vec![0u8; SIZE * SIZE];
    let mut window = [0; 4];
    for number in 0..4000 {
        let segments = scene(number, &mut rng);
        for early_completion in [false, true] {
            lcd::take_ops();
            let mut writer = ChunkWriter::new(&mut buffers, &mut panel);
            for s in &segments {
                if early_completion && s.y % 3 == 0 && lcd::is_busy() {
                    lcd::finish();
                }
                writer.line(s.y, s.x0, s.x1, |row| {
                    assert_eq!(row.len(), s.x1 - s.x0);
                    for (x, p) in (s.x0..).zip(row) {
                        *p = big_endian(pixel(x, s.y, number));
                    }
                });
            }
            let stats = writer.finish();
            assert!(!lcd::is_busy() && panel.take_done(0).is_none(), "scene {number}: a transfer is left");
            assert_eq!(stats.line_callbacks as usize, segments.len());

            image.fill(0xBEEF);
            writes.fill(0);
            let sent = transfers(&mut window);
            assert_eq!(stats.draw_calls as usize, sent.len());
            for ([x0, x1, y0, y1], data) in sent {
                assert!((x0 | x1 | y0 | y1) % 2 == 0, "scene {number}: odd window {x0}..{x1} {y0}..{y1}");
                assert!((x1 - x0) * (y1 - y0) <= SIZE * LINES, "scene {number}: too large for a chunk");
                assert_eq!(data.len(), (x1 - x0) * (y1 - y0) * 2);
                for (y, line) in (y0..y1).zip(data.chunks((x1 - x0) * 2)) {
                    for (x, p) in (x0..x1).zip(line.chunks(2)) {
                        image[y * SIZE + x] = u16::from_be_bytes([p[0], p[1]]);
                        writes[y * SIZE + x] += 1;
                    }
                }
            }
            for s in &segments {
                for x in s.x0..s.x1 {
                    let i = s.y * SIZE + x;
                    assert_eq!((image[i], writes[i]), (pixel(x, s.y, number), 1), "scene {number}: {x},{}", s.y);
                    writes[i] = 0;
                }
            }
            assert!(writes.iter().all(|w| *w == 0), "scene {number}: pixels outside of the dirty region");
        }
    }
}

fn logged(text: &str) -> usize {
    fake::log::lines().iter().filter(|l| l.contains(text)).count()
}
fn full_frame(buffers: &mut ChunkBuffers, panel: &mut LcdPanel) -> usize {
    let mut writer = ChunkWriter::new(buffers, panel);
    for y in 0..SIZE {
        writer.line(y, 0, SIZE, |row| row.fill(big_endian(y as u16)));
    }
    writer.finish().draw_calls as usize
}
#[test]
fn a_lost_completion_is_dropped_after_250_ms() {
    let _g = fake::start();
    let mut panel = block_on(LcdPanel::start(&PANEL)).unwrap();
    let mut buffers = ChunkBuffers::new(SIZE, LINES).unwrap();
    fake::log::reset();
    lcd::set_completion(Completion::Never);
    let start = pm_hal::time::now_ms();
    let draws = full_frame(&mut buffers, &mut panel);
    assert_eq!(draws, SIZE.div_ceil(LINES));
    assert_eq!(pm_hal::time::now_ms() - start, 250 * draws as i64);
    assert_eq!(logged("panel transfer completion timed out; dropping it"), draws);
    // The next frame works again, with all three buffers.
    lcd::set_completion(Completion::OnWait);
    assert_eq!(full_frame(&mut buffers, &mut panel), draws);
}
#[test]
fn a_failed_transfer_only_loses_its_own_lines() {
    let _g = fake::start();
    let mut panel = block_on(LcdPanel::start(&PANEL)).unwrap();
    let mut buffers = ChunkBuffers::new(SIZE, LINES).unwrap();
    fake::log::reset();
    lcd::take_ops();
    lcd::fail_color(ACCUMULATORS as u32 + 1);
    let draws = full_frame(&mut buffers, &mut panel);
    assert_eq!(transfers(&mut [PANEL.gap.0, PANEL.gap.0, 0, 0]).len(), draws - ACCUMULATORS - 1);
    assert_eq!(logged("draw_bitmap failed for chunk 0,0 466x14"), 1);
}

#[test]
fn page_rows_match_a_per_pixel_model() {
    const W: usize = 13;
    const H: usize = 9;
    let images: [Vec<i32>; 2] = [1, 2].map(|p| (0..W * H).map(|i| 10000 * p + i as i32).collect());
    use RenderingRotation::*;
    for rotation in [NoRotation, Rotate90, Rotate180, Rotate270] {
        let offset = |x: i32| {
            let expected = match rotation {
                Rotate90 => (0, x),
                Rotate180 => (-x, 0),
                Rotate270 => (0, -x),
                _ => (x, 0),
            };
            let offset = native_page_offset(rotation, x as f32, 0.0);
            assert_eq!((offset.x, offset.y), expected);
            offset
        };
        for direction in [-1, 1] {
            for distance in 1..=3 {
                for travel in -2..=3 * W as i32 + 2 {
                    let offsets: [PageOffset; 2] =
                        [offset(-direction * travel), offset(direction * (distance * W as i32 - travel))];
                    for y in 0..H {
                        let mut guarded = [-77; W + 2];
                        compose_page_row(&mut guarded[1..=W], y, W, H, [&images[0], &images[1]], offsets, -1);
                        assert_eq!((guarded[0], guarded[W + 1]), (-77, -77));
                        for x in 0..W {
                            let mut expected = -1;
                            for (p, o) in offsets.iter().enumerate() {
                                let (sx, sy) = (x as i32 - o.x, y as i32 - o.y);
                                if (0..W as i32).contains(&sx) && (0..H as i32).contains(&sy) {
                                    expected = 10000 * (p as i32 + 1) + sy * W as i32 + sx;
                                }
                            }
                            assert_eq!(guarded[x + 1], expected);
                        }
                    }
                }
            }
        }
    }
}
