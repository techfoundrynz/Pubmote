//! Collects rendered lines into DMA chunks and streams them to the panel.
//!
//! The renderer calls back once per dirty rectangle and line, so lines of rectangles that overlap
//! vertically alternate. One accumulator per rectangle keeps every chunk contiguous, which gives
//! few and even-aligned panel windows. While one chunk is on its way, rendering goes on in another.
use core::ffi::CStr;
use pm_drivers::panel::{LcdPanel, Window};
use pm_hal::{lcd::Chunk, time::now_us};
use pm_ui::slint::platform::software_renderer::Rgb565BigEndianPixel;

pub(super) const TAG: &CStr = c"slint_platform";
/// One per rectangle of Slint's dirty region.
pub const ACCUMULATORS: usize = 3;
/// A frame takes tens of milliseconds, so a completion this late is lost. The event loop must not
/// wait longer: the watchdog is fed from it.
pub(super) const RETIRE_MS: u32 = 250;

/// The panel takes big endian pixels, so the renderer writes them that way.
pub type Pixel = Rgb565BigEndianPixel;
const PIXEL_BYTES: usize = size_of::<Pixel>();

/// The three staging buffers in internal DMA RAM. A slot is empty while the panel bus owns it.
pub struct ChunkBuffers {
    slots: [Option<Chunk>; ACCUMULATORS],
    /// Width of the panel.
    width: usize,
    /// Full-width lines that fit in one buffer.
    lines: usize,
}
impl ChunkBuffers {
    /// `Err` has the number of the buffer that did not fit in memory.
    pub fn new(width: usize, lines: usize) -> Result<Self, usize> {
        let mut slots = [const { None }; ACCUMULATORS];
        for (i, slot) in slots.iter_mut().enumerate() {
            *slot = Some(Chunk::new(width * lines * PIXEL_BYTES).ok_or(i)?);
        }
        Ok(ChunkBuffers { slots, width, lines })
    }
    fn pixels(&mut self, slot: usize) -> &mut [Pixel] {
        bytemuck::cast_slice_mut(self.slots[slot].as_mut().expect("chunk is on the bus"))
    }
    /// A buffer in internal RAM for one line, while no frame is being sent.
    pub fn scratch(&mut self) -> &mut [Pixel] {
        self.pixels(0)
    }
}

#[derive(Clone, Copy, Default)]
struct Accumulator {
    x0: usize,
    x1: usize,
    y0: usize,
    lines: usize,
    capacity: usize,
}
impl Accumulator {
    fn next_line(&self) -> usize {
        self.y0 + self.lines
    }
}

/// Time and work of one frame, for the FPS overlay and the performance log.
#[derive(Clone, Copy, Default, Debug)]
pub struct FrameStats {
    /// When the first line was ready to render: everything before is scene preparation.
    pub first_line_us: i64,
    pub line_callbacks: u32,
    pub render_us: i64,
    /// Waiting for the panel.
    pub wait_us: i64,
    /// Starting transfers.
    pub draw_us: i64,
    pub draw_calls: u32,
}

/// Takes the lines of one frame.
pub trait LineSink {
    /// Renders one line of a rectangle. The lines of a rectangle come from top to bottom.
    fn line(&mut self, y: usize, x0: usize, x1: usize, render: impl FnOnce(&mut [Pixel]));
    /// After the last line.
    fn finish(self) -> FrameStats;
}

/// Sends one frame. Call [`finish`](Self::finish) at the end: it waits for the last transfer.
pub struct ChunkWriter<'a> {
    buffers: &'a mut ChunkBuffers,
    panel: &'a mut LcdPanel,
    acc: [Accumulator; ACCUMULATORS],
    /// The buffer that the DMA reads. Every draw first waits for the one before, so there is never
    /// more than one.
    in_flight: Option<usize>,
    pub stats: FrameStats,
}
impl<'a> ChunkWriter<'a> {
    pub fn new(buffers: &'a mut ChunkBuffers, panel: &'a mut LcdPanel) -> Self {
        ChunkWriter { buffers, panel, acc: Default::default(), in_flight: None, stats: Default::default() }
    }
    /// Waits for the transfer in flight and takes its buffer back.
    fn retire(&mut self) {
        let Some(slot) = self.in_flight.take() else { return };
        let start = now_us();
        let Some((chunk, done)) = self.panel.take_done(RETIRE_MS) else {
            panic!("the panel bus lost a chunk");
        };
        if !done {
            pm_hal::logw!(TAG, "panel transfer completion timed out; dropping it");
        }
        self.buffers.slots[slot] = Some(chunk);
        self.stats.wait_us += now_us() - start;
    }
    fn flush(&mut self, slot: usize) {
        let acc = self.acc[slot];
        if acc.lines == 0 {
            return;
        }
        self.retire();
        let chunk = self.buffers.slots[slot].take().expect("chunk is on the bus");
        let start = now_us();
        let result = self.panel.draw(Window { x0: acc.x0, y0: acc.y0, x1: acc.x1, y1: acc.next_line() }, chunk);
        self.stats.draw_us += now_us() - start;
        self.stats.draw_calls += 1;
        match result {
            Ok(()) => self.in_flight = Some(slot),
            // Nothing was queued, so no completion will come.
            Err((_, chunk)) => {
                self.buffers.slots[slot] = Some(chunk);
                pm_hal::logw!(
                    TAG,
                    "draw_bitmap failed for chunk {},{} {}x{}",
                    acc.x0,
                    acc.y0,
                    acc.x1 - acc.x0,
                    acc.lines
                );
            }
        }
        self.acc[slot].lines = 0;
    }
    /// The accumulator that takes this line, with room for it.
    fn accumulator_for(&mut self, y: usize, x0: usize, x1: usize) -> usize {
        // Continue whichever accumulator this line extends; otherwise take a free one, and if none
        // is free flush the fullest.
        let extends = |a: &Accumulator| a.lines > 0 && a.x0 == x0 && a.x1 == x1 && a.next_line() == y;
        let mut slot = if let Some(i) = self.acc.iter().position(extends) {
            i
        } else if let Some(i) = self.acc.iter().position(|a| a.lines == 0) {
            i
        } else {
            let mut fullest = 0;
            for i in 1..ACCUMULATORS {
                if self.acc[i].lines > self.acc[fullest].lines {
                    fullest = i;
                }
            }
            self.flush(fullest);
            fullest
        };
        if self.acc[slot].lines == self.acc[slot].capacity {
            self.flush(slot);
        }
        if self.acc[slot].lines == 0 {
            // The DMA may still read the buffer that was just flushed. Use an idle one if there is
            // one, so that rendering overlaps the transfer even with a single dirty rectangle.
            if let Some(idle) = (0..ACCUMULATORS).find(|&i| self.acc[i].lines == 0 && self.in_flight != Some(i)) {
                slot = idle;
            }
            // Lines are packed at the width of the rectangle, so narrow ones get more lines into a
            // buffer. An even count keeps every panel window aligned.
            let capacity = (self.buffers.width * self.buffers.lines / (x1 - x0)) & !1;
            self.acc[slot] = Accumulator { x0, x1, y0: y, lines: 0, capacity };
        }
        slot
    }
    /// Renders one line of a dirty rectangle into a chunk. Lines come from top to bottom, and the
    /// window is already even: the renderer rounds the dirty region.
    pub fn line(&mut self, y: usize, x0: usize, x1: usize, render: impl FnOnce(&mut [Pixel])) {
        if self.stats.line_callbacks == 0 {
            self.stats.first_line_us = now_us();
        }
        self.stats.line_callbacks += 1;
        // A skipped line ends a rectangle. Send it before rendering later ones when the bus is idle.
        if self.in_flight.is_none()
            && let Some(i) = self.acc.iter().position(|a| a.lines > 0 && a.next_line() < y)
        {
            self.flush(i);
        }
        let slot = self.accumulator_for(y, x0, x1);
        // Never write to the buffer that is being sent.
        if self.in_flight == Some(slot) {
            self.retire();
        }
        let width = x1 - x0;
        let start = self.acc[slot].lines * width;
        render(&mut self.buffers.pixels(slot)[start..start + width]);
        self.acc[slot].lines += 1;
        // Start a full buffer while later lines are still being rendered.
        if self.acc[slot].lines == self.acc[slot].capacity && self.in_flight.is_none() {
            self.flush(slot);
        }
    }
    /// Sends what is left and waits for the last transfer.
    pub fn finish(mut self) -> FrameStats {
        for slot in 0..ACCUMULATORS {
            self.flush(slot);
        }
        // Everything since the first line that was not waiting for the panel or a draw call. Timing
        // each line instead would cost milliseconds per frame.
        if self.stats.line_callbacks > 0 {
            let spent = now_us() - self.stats.first_line_us;
            self.stats.render_us = (spent - self.stats.wait_us - self.stats.draw_us).max(0);
        }
        self.retire();
        self.stats
    }
}
impl LineSink for ChunkWriter<'_> {
    fn line(&mut self, y: usize, x0: usize, x1: usize, render: impl FnOnce(&mut [Pixel])) {
        ChunkWriter::line(self, y, x0, x1, render)
    }
    fn finish(self) -> FrameStats {
        ChunkWriter::finish(self)
    }
}
/// A frame that is dropped halfway (a panic in a test) still gives its buffer back.
impl Drop for ChunkWriter<'_> {
    fn drop(&mut self) {
        self.retire();
    }
}
