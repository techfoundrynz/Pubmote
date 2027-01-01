//! The renderer with whole frames: every change reaches the panel, in step with its TE signal.
use pm_drivers::panel::{LcdPanel, PanelConfig, PanelKind};
use pm_hal::{
    exec::block_on,
    fake::{
        self,
        lcd::{self, Completion, Op},
    },
    lcd_types::{Bus, Wires},
    time::now_ms,
};
use pm_screens::display::{
    chunks::{LineSink, Pixel},
    frames::{FrameBuffers, Frames, STRIPE_LINES},
};
use pm_ui::slint::platform::software_renderer::Rgb565BigEndianPixel;

const W: usize = 280;
/// Not a multiple of the stripes.
const H: usize = 456;
const TE: i32 = 7;
/// A panel with 60 pictures per second.
const REFRESH_MS: u32 = 17;
const PANEL: PanelConfig = PanelConfig {
    kind: PanelKind::Co5300,
    bus: Bus { clk: 1, cs: 2, wires: Wires::Quad { data: [3, 4, 5, 6] }, hz: 80_000_000 },
    reset: None,
    backlight: None,
    backlight_inverted: false,
    gap: (20, 0),
};

fn start(te: Option<i32>) -> Frames {
    lcd::attach_panel(W, H, PANEL.gap);
    let panel = block_on(LcdPanel::start(&PANEL)).unwrap();
    let frames = FrameBuffers::new(W, H).unwrap().start_frames(panel, te).unwrap();
    fake::exec::run_until_idle();
    lcd::take_ops();
    frames
}
fn native(value: u16) -> Pixel {
    Rgb565BigEndianPixel(value.to_be())
}
/// Draws rectangles `[x0, x1, y0, y1]` in one colour, line by line as Slint does, and hands the frame over.
fn draw(frames: &mut Frames, model: &mut [u16], rects: &[[usize; 4]], colour: u16) {
    block_on(frames.ready());
    let mut writer = frames.writer(false);
    for y in 0..H {
        for &[x0, x1, y0, y1] in rects {
            if (y0..y1).contains(&y) {
                writer.line(y, x0, x1, |row| {
                    assert_eq!(row.len(), x1 - x0);
                    row.fill(native(colour));
                });
                model[y * W + x0..y * W + x1].fill(colour);
            }
        }
    }
    writer.finish();
    block_on(frames.submit());
}
/// The first rows of all pixel transfers, with their times.
fn transfers() -> Vec<(i64, usize)> {
    let mut row = 0;
    let ops = lcd::take_ops().into_iter().filter_map(|(time, op)| match op {
        Op::Write(header, params) if header[2] == 0x2B => {
            row = u16::from_be_bytes([params[0], params[1]]) as usize;
            None
        }
        Op::Color(..) => Some((time, row)),
        _ => None,
    });
    ops.collect()
}
fn commands() -> Vec<u8> {
    let ops = lcd::take_ops().into_iter();
    ops.filter_map(|(_, op)| if let Op::Write(header, _) = op { Some(header[2]) } else { None }).collect()
}
/// Pulses on the TE pin, for ever.
fn refresh() {
    fake::exec::spawn(async {
        loop {
            pm_hal::time::delay_ticks(REFRESH_MS).await;
            fake::gpio::drive(TE, true);
            fake::gpio::drive(TE, false);
        }
    });
}

#[test]
fn random_changes_reach_the_panel() {
    let _g = fake::start();
    let mut frames = start(None);
    let mut model = vec![0; W * H];
    draw(&mut frames, &mut model, &[[0, W, 0, H]], 1);
    let mut seed = 7u64;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % n
    };
    for round in 2..300 {
        let rects: Vec<_> = (0..1 + below(3))
            .map(|_| {
                let (x0, y0) = (2 * below(W / 2), 2 * below(H / 2));
                let size = if below(4) == 0 { H } else { 40 };
                [x0, (x0 + 2 + 2 * below(size / 2)).min(W), y0, (y0 + 2 + 2 * below(size / 2)).min(H)]
            })
            .collect();
        draw(&mut frames, &mut model, &rects, round);
        // Sometimes two frames are on their way.
        if below(2) == 0 {
            fake::exec::run_until_idle();
            assert!(lcd::panel().pixels == model, "round {round}, {rects:?}");
        }
    }
}

#[test]
fn only_changed_stripes_are_sent() {
    let _g = fake::start();
    let mut frames = start(None);
    let mut model = vec![0; W * H];
    let mut sent = |rects: &[[usize; 4]], colour| {
        draw(&mut frames, &mut model, rects, colour);
        fake::exec::run_until_idle();
        transfers().into_iter().map(|(_, row)| row / STRIPE_LINES).collect::<Vec<_>>()
    };
    assert_eq!(sent(&[[0, W, 0, H]], 1), (0..H.div_ceil(STRIPE_LINES)).collect::<Vec<_>>());
    assert_eq!(sent(&[[10, 20, 14, 18], [0, W, 450, 456]], 2), [0, 1, 28]);
    assert_eq!(sent(&[[10, 20, 100, 102]], 3), [6]);
    assert_eq!(sent(&[], 4), [] as [usize; 0]);
    assert_eq!(sent(&[[10, 20, 14, 16]], 5), [0]);
}

/// A page slide goes past the canvas.
#[test]
fn a_composed_frame_is_replaced_by_the_next_full_repaint() {
    let _g = fake::start();
    let mut frames = start(None);
    let mut model = vec![0; W * H];
    draw(&mut frames, &mut model, &[[0, W, 0, H]], 1);
    for composed in 1..4 {
        for _ in 0..composed {
            block_on(frames.ready());
            let mut writer = frames.writer(true);
            (0..H).for_each(|y| writer.line(y, 0, W, |row| row.fill(native(y as u16))));
            writer.finish();
            block_on(frames.submit());
            fake::exec::run_until_idle();
            assert!(lcd::panel().pixels.iter().enumerate().all(|(i, pixel)| *pixel == (i / W) as u16));
        }
        draw(&mut frames, &mut model, &[[0, W, 0, H]], 50);
        for colour in 60..63 {
            draw(&mut frames, &mut model, &[[4, 8, 4, 30 * composed]], colour);
        }
        fake::exec::run_until_idle();
        assert!(lcd::panel().pixels == model);
    }
}

#[test]
fn frames_start_with_a_refresh_of_the_panel() {
    let _g = fake::start();
    let mut frames = start(Some(TE));
    refresh();
    let mut model = vec![0; W * H];
    fake::exec::run_for_ms(REFRESH_MS as u64 + 5);
    let start = now_ms();
    let count = 20;
    for colour in 0..count {
        draw(&mut frames, &mut model, &[[0, W, 0, H]], colour);
        if colour < 2 {
            assert_eq!((now_ms(), transfers().len()), (start, 0));
        } else {
            fake::exec::run_for_ms(5); // The fake panel takes a frame in no time.
        }
    }
    fake::exec::run_for_ms(60);
    assert!(lcd::panel().pixels == model);
    let starts: Vec<_> = transfers().into_iter().filter(|(_, row)| *row == 0).map(|(time, _)| time).collect();
    assert_eq!(starts.len(), count as usize);
    assert!(starts.iter().all(|time| (time - start + 5) % (REFRESH_MS as i64) < 2), "{starts:?}");
}

#[test]
fn a_panel_without_a_signal_still_shows_everything() {
    let _g = fake::start();
    let mut frames = start(Some(TE));
    let mut model = vec![0; W * H];
    fake::exec::run_for_ms(1000);
    let start = now_ms();
    for colour in 0..20 {
        draw(&mut frames, &mut model, &[[0, W, 0, H]], colour);
    }
    fake::exec::run_until_idle();
    assert!(lcd::panel().pixels == model);
    // Only the first one waited.
    assert_eq!(now_ms() - start, 50);
    let missing = || fake::log::lines().iter().filter(|line| line.contains("no TE signal")).count();
    assert_eq!(missing(), 1);
    // The signal comes back.
    fake::exec::run_for_ms(11_000);
    refresh();
    fake::exec::run_for_ms(5);
    lcd::take_ops();
    let start = now_ms();
    draw(&mut frames, &mut model, &[[0, W, 0, H]], 30);
    fake::exec::run_for_ms(20);
    assert_eq!(transfers()[0].0 - start, REFRESH_MS as i64 - 5);
    assert_eq!(missing(), 1);
}

#[test]
fn the_panel_gives_the_signal_only_if_somebody_waits_for_it() {
    let _g = fake::start();
    for (te, expected) in [(None, 0), (Some(TE), 1)] {
        lcd::reset();
        let panel = block_on(LcdPanel::start(&PANEL)).unwrap();
        assert!(!commands().contains(&0x35));
        fake::exec::reset();
        let _frames = FrameBuffers::new(W, H).unwrap().start_frames(panel, te).unwrap();
        fake::exec::run_until_idle();
        assert_eq!(commands().iter().filter(|command| **command == 0x35).count(), expected);
        fake::exec::reset();
    }
}

#[test]
fn a_lost_completion_or_a_failed_transfer_keeps_the_stripe() {
    let _g = fake::start();
    let mut frames = start(None);
    let mut model = vec![0; W * H];
    lcd::set_completion(Completion::Never);
    draw(&mut frames, &mut model, &[[0, W, 0, 20]], 1);
    fake::exec::run_until_idle();
    lcd::set_completion(Completion::OnWait);
    lcd::fail_color(2);
    draw(&mut frames, &mut model, &[[0, W, 0, 20]], 2);
    draw(&mut frames, &mut model, &[[0, W, 0, H]], 3);
    fake::exec::run_until_idle();
    assert!(lcd::panel().pixels == model);
}
