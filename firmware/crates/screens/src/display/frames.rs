//! The renderer for a chip with fast PSRAM: whole pictures, sent in step with the refresh of the panel.
//!
//! Slint draws into one picture, the canvas. The parts that changed are copied into one of two frames, and a
//! task on [`Exec::Display`] sends that frame while the next one is drawn. It waits for the TE signal first.
//! The panel then never shows half of a new picture, as long as sending a frame takes less time than
//! showing one.
//!
//! See `docs/render-performance.md` for why the ESP32-S3 does not use it.
use crate::display::{
    chunks::{FrameStats, LineSink, Pixel, RETIRE_MS, TAG},
    panel::{self, Requests},
};
use alloc::vec::Vec;
use core::{
    ops::Range,
    sync::atomic::{AtomicU32, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_drivers::panel::{LcdPanel, Window};
use pm_hal::{Edge, EspResult, Exec, Mode, Pool, Pull, exec, gpio, heap::Buffer, lcd::Chunk, time::now_us};

/// Lines of one transfer. A transfer has at most 32 KB. With an even width, 16 lines fill whole cache lines.
pub const STRIPE_LINES: usize = 16;
/// One is sent while the other is filled.
const FRAMES: usize = 2;
const PIXEL_BYTES: usize = size_of::<Pixel>();

/// One picture in the memory that the DMA reads, in stripes from top to bottom.
struct SendFrame {
    id: usize,
    /// Only empty during a transfer.
    stripes: Vec<Option<Chunk>>,
    /// The stripes that the panel does not have yet.
    changed: Vec<bool>,
}
impl SendFrame {
    fn stripe(&mut self, stripe: usize) -> &mut [Pixel] {
        bytemuck::cast_slice_mut(self.stripes[stripe].as_mut().expect("stripe is on the bus"))
    }
    /// Sends the changed stripes. Blocks until the panel has them.
    fn send(&mut self, panel: &mut LcdPanel, width: usize, height: usize) {
        for (i, changed) in self.changed.iter_mut().enumerate() {
            if !core::mem::take(changed) {
                continue;
            }
            let chunk = self.stripes[i].take().expect("stripe is on the bus");
            let y0 = i * STRIPE_LINES;
            let window = Window { x0: 0, y0, x1: width, y1: (y0 + STRIPE_LINES).min(height) };
            self.stripes[i] = Some(match panel.draw(window, chunk) {
                Ok(()) => {
                    let Some((chunk, done)) = panel.take_done(RETIRE_MS) else {
                        panic!("the panel bus lost a stripe");
                    };
                    if !done {
                        pm_hal::logw!(TAG, "panel transfer completion timed out; dropping it");
                    }
                    chunk
                }
                Err((_, chunk)) => {
                    pm_hal::logw!(TAG, "draw_bitmap failed for stripe {i}");
                    chunk
                }
            });
        }
    }
}

enum Order {
    Frame(SendFrame),
    Requests(Requests),
}
/// Frames and settings, in the order in which the UI asked for them.
static ORDERS: Channel<CriticalSectionRawMutex, Order, 4> = Channel::new();
/// Frames that the panel has.
static SENT: Channel<CriticalSectionRawMutex, SendFrame, FRAMES> = Channel::new();

/// The TE signal of the panel.
struct Refresh {
    /// After a missing signal, do not wait for the next one before this time.
    retry_us: i64,
}
/// When the last refresh started, in microseconds. Wraps.
static REFRESHED_US: AtomicU32 = AtomicU32::new(0);
static REFRESH: Signal<CriticalSectionRawMutex, ()> = Signal::new();
impl Refresh {
    /// A refresh that started this short a time ago still counts: the panel has not reached the first lines.
    const FRESH_US: u32 = 2_000;
    /// More than two refreshes of the slowest panel.
    const TIMEOUT: Duration = Duration::from_millis(50);
    const RETRY_US: i64 = 10_000_000;

    fn start(panel: &mut LcdPanel, pin: i32) -> EspResult<Refresh> {
        gpio::config(pin, Mode::Input, Pull::None, Edge::Rising)?;
        gpio::isr_add(pin, || {
            REFRESHED_US.store(now_us() as u32, SeqCst);
            REFRESH.signal(());
        })?;
        panel.enable_te()?;
        Ok(Refresh { retry_us: 0 })
    }
    /// Waits for the start of a refresh. Without a signal, pictures come out all the same, but may tear.
    async fn wait(&mut self) {
        if now_us() < self.retry_us {
            return;
        }
        REFRESH.reset();
        if (now_us() as u32).wrapping_sub(REFRESHED_US.load(SeqCst)) < Self::FRESH_US {
            return;
        }
        if with_timeout(Self::TIMEOUT, REFRESH.wait()).await.is_err() {
            pm_hal::logw!(TAG, "no TE signal from the panel; sending without it");
            self.retry_us = now_us() + Self::RETRY_US;
        }
    }
}
/// Sends what the UI orders. Owns the panel. On [`Exec::Display`], where it may block.
async fn present_task(mut panel: LcdPanel, te: Option<i32>, width: usize, height: usize) {
    let mut refresh = te.and_then(|pin| {
        let refresh = Refresh::start(&mut panel, pin);
        refresh.inspect_err(|e| pm_hal::logw!(TAG, "TE does not work: {}", e.name())).ok()
    });
    loop {
        match ORDERS.receive().await {
            Order::Requests(requests) => panel::apply(&mut panel, requests),
            Order::Frame(mut frame) => {
                if let Some(refresh) = &mut refresh {
                    refresh.wait().await;
                }
                frame.send(&mut panel, width, height);
                let _ = SENT.try_send(frame);
            }
        }
    }
}

/// All memory of this renderer.
pub struct FrameBuffers {
    width: usize,
    height: usize,
    /// What Slint has drawn.
    canvas: Buffer,
    /// One line in internal RAM. Text and shadows read the pixels again while they are drawn.
    line: Buffer,
    /// The one that is filled next. The others are in [`SENT`], [`ORDERS`] or on their way to the panel.
    next: Option<SendFrame>,
    /// Stripes in which a frame is older than the canvas.
    stale: [Vec<bool>; FRAMES],
    /// Stripes that the current picture has drawn.
    drawn: Vec<bool>,
}
impl FrameBuffers {
    /// `None` when out of memory. `width` must be even.
    pub fn new(width: usize, height: usize) -> Option<FrameBuffers> {
        let stripes = height.div_ceil(STRIPE_LINES);
        ORDERS.clear();
        SENT.clear();
        for id in 0..FRAMES {
            let chunk = || Chunk::in_psram(width * STRIPE_LINES * PIXEL_BYTES).map(Some);
            let frame = SendFrame {
                id,
                stripes: (0..stripes).map(|_| chunk()).collect::<Option<_>>()?,
                changed: alloc::vec![false; stripes],
            };
            let _ = SENT.try_send(frame);
        }
        Some(FrameBuffers {
            width,
            height,
            canvas: Buffer::new(width * height * PIXEL_BYTES, Pool::Psram)?,
            line: Buffer::new(width * PIXEL_BYTES, Pool::Internal)?,
            next: None,
            stale: [const { Vec::new() }; FRAMES].map(|_: Vec<bool>| alloc::vec![true; stripes]),
            drawn: alloc::vec![false; stripes],
        })
    }
    /// PSRAM that [`new`](Self::new) needs.
    pub const fn bytes(width: usize, height: usize) -> usize {
        width * (height + FRAMES * height.next_multiple_of(STRIPE_LINES)) * PIXEL_BYTES
    }
    /// Starts to send with a panel that is ready. `te` is the pin of its TE signal.
    pub fn start_frames(self, panel: LcdPanel, te: Option<i32>) -> EspResult<Frames> {
        let (width, height) = (self.width, self.height);
        exec::start(Exec::Display, move |spawner| {
            spawner.spawn(present_task(panel, te, width, height)).expect("no memory for a task");
        })?;
        Ok(Frames(self))
    }
}

/// Draws pictures for a panel that [`present_task`] owns.
pub struct Frames(FrameBuffers);
impl Frames {
    /// Sends settings of the panel after the frames so far.
    pub(super) async fn request(&mut self, requests: Requests) {
        ORDERS.send(Order::Requests(requests)).await;
    }
    /// Waits until there is a frame to draw into. Without this, the UI would get ahead of the panel.
    pub async fn ready(&mut self) {
        if self.0.next.is_none() {
            self.0.next = Some(SENT.receive().await);
        }
    }
    /// Sends the last picture, if it changed anything.
    pub async fn submit(&mut self) {
        if let Some(frame) = self.0.next.take_if(|frame| frame.changed.contains(&true)) {
            ORDERS.send(Order::Frame(frame)).await;
        }
    }
    /// Waits until the panel has everything.
    pub async fn sent(&mut self) {
        self.ready().await;
        let other = SENT.receive().await;
        let _ = SENT.try_send(other);
    }
    /// Draws the next picture. Call [`ready`](Self::ready) before. `whole` is for a picture that does not
    /// come from Slint: it goes past the canvas, and Slint must repaint everything after it.
    pub fn writer(&mut self, whole: bool) -> FrameWriter<'_> {
        FrameWriter { buffers: &mut self.0, whole, stats: FrameStats::default() }
    }
    /// A buffer in internal RAM for one line.
    pub(super) fn scratch(&mut self) -> &mut [Pixel] {
        bytemuck::cast_slice_mut(&mut self.0.line)
    }
}

pub struct FrameWriter<'a> {
    buffers: &'a mut FrameBuffers,
    whole: bool,
    stats: FrameStats,
}
impl LineSink for FrameWriter<'_> {
    fn line(&mut self, y: usize, x0: usize, x1: usize, render: impl FnOnce(&mut [Pixel])) {
        if self.stats.line_callbacks == 0 {
            self.stats.first_line_us = now_us();
        }
        self.stats.line_callbacks += 1;
        let b = &mut *self.buffers;
        let (stripe, width) = (y / STRIPE_LINES, b.width);
        b.drawn[stripe] = true;
        if self.whole {
            let start = y % STRIPE_LINES * width;
            render(&mut b.next.as_mut().expect("no frame").stripe(stripe)[start + x0..start + x1]);
        } else {
            let line = &mut bytemuck::cast_slice_mut::<u8, Pixel>(&mut b.line)[x0..x1];
            render(line);
            let start = y * width;
            bytemuck::cast_slice_mut::<u8, Pixel>(&mut b.canvas)[start + x0..start + x1].copy_from_slice(line);
        }
    }
    fn finish(mut self) -> FrameStats {
        let FrameBuffers { width, height, canvas, next, stale, drawn, .. } = &mut *self.buffers;
        let frame = next.as_mut().expect("no frame");
        let copy_start = now_us();
        if self.stats.line_callbacks > 0 {
            self.stats.render_us = copy_start - self.stats.first_line_us;
        }
        for (stripe, drawn) in drawn.iter_mut().enumerate() {
            let drawn = core::mem::take(drawn);
            frame.changed[stripe] |= drawn;
            if self.whole {
                stale[frame.id][stripe] |= drawn;
                continue;
            }
            stale.iter_mut().for_each(|stale| stale[stripe] |= drawn);
            // Also what the frame before this one has changed: it went into the other one.
            if frame.changed[stripe] && core::mem::take(&mut stale[frame.id][stripe]) {
                let rows: Range<usize> = stripe * STRIPE_LINES..((stripe + 1) * STRIPE_LINES).min(*height);
                let pixels = &bytemuck::cast_slice::<u8, Pixel>(canvas)[rows.start * *width..rows.end * *width];
                frame.stripe(stripe)[..pixels.len()].copy_from_slice(pixels);
                self.stats.draw_calls += 1;
            }
        }
        self.stats.draw_us = now_us() - copy_start;
        self.stats
    }
}
