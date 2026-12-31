//! Slides between two full pages from snapshots in PSRAM, instead of rendering both each frame.
//!
//! Only for opaque pages: sideways, and for the menu over the stats page unless a finger drags it. The two snapshots are composed line by line into the ordinary
//! DMA chunks.
use crate::display::{
    chunks::{ChunkBuffers, Pixel, TAG},
    event_loop::{UiWindowAdapter, hold_clock},
    perf::INCOMING_PAGES_DRAWN,
};
use core::{ops::Range, sync::atomic::Ordering::SeqCst};
use pm_hal::{Pool, heap::Buffer, time::now_us};
use pm_ui::slint::{
    Color, Rgb8Pixel, SharedString,
    platform::{
        software_renderer::{LineBufferProvider, RenderingRotation, RepaintBufferType},
        update_timers_and_animations,
    },
};

/// How far a page is moved, in panel pixels.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct PageOffset {
    pub x: i32,
    pub y: i32,
}
/// Fills one panel row from two pages. The second page covers the first one. Each pixel is written only
/// once: filling the row first would cost 2 ms per frame, more than the panel transfer leaves.
pub fn compose_page_row<P: Copy>(
    row: &mut [P],
    y: usize,
    width: usize,
    height: usize,
    images: [&[P]; 2],
    offsets: [PageOffset; 2],
    background: P,
) {
    let w = width as i32;
    // The columns that a page covers, and where its row starts in the image.
    let span = |PageOffset { x, y: offset_y }| {
        let source_y = y as i32 - offset_y;
        let visible = (0..height as i32).contains(&source_y) && x.abs() < w;
        if visible { (x.max(0), w.min(w + x), source_y * w - x) } else { (0, 0, 0) }
    };
    let copy = |row: &mut [P], image: &[P], left: i32, right: i32, start: i32| {
        if left < right {
            let source = (start + left) as usize..(start + right) as usize;
            row[left as usize..right as usize].copy_from_slice(&image[source]);
        }
    };
    let (left, right, start) = span(offsets[1]);
    copy(row, images[1], left, right, start);
    let (under_left, under_right, under_start) = span(offsets[0]);
    // The columns on both sides of the second page.
    for (from, to) in [(0, left), (right, w)] {
        let (a, b) = (under_left.clamp(from, to), under_right.clamp(from, to));
        copy(row, images[0], a, b, under_start);
        row[from as usize..a as usize].fill(background);
        row[b as usize..to as usize].fill(background);
    }
}
/// Turns the distance on the upright screen into panel pixels.
pub fn native_page_offset(rotation: RenderingRotation, x: f32, y: f32) -> PageOffset {
    let (x, y) = (libm::roundf(x) as i32, libm::roundf(y) as i32);
    match rotation {
        RenderingRotation::Rotate90 => PageOffset { x: -y, y: x },
        RenderingRotation::Rotate180 => PageOffset { x: -x, y: -y },
        RenderingRotation::Rotate270 => PageOffset { x: y, y: -x },
        _ => PageOffset { x, y },
    }
}

/// What the UI says about the current page change.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct PageSlideState {
    pub available: bool,
    pub active: bool,
    /// A page is not at its place: under a finger, or on its way.
    pub moving: bool,
    pub current: i32,
    pub outgoing: i32,
    pub incoming_x: f32,
    pub outgoing_x: f32,
    /// The menu over the stats page.
    pub menu_y: f32,
    /// The stats page comes in: under the menu, or beside the lights or the BMS of the board.
    pub menu_closes: bool,
    pub background: Rgb8Pixel,
}
/// Everything on the menu page that can change, except the focus mark and a pressed button.
#[derive(Clone, PartialEq, Debug)]
pub struct MenuLook {
    pub connect: Option<SharedString>,
    pub pocket_mode: bool,
    pub dimming: SharedString,
    pub led: SharedString,
    pub joystick: bool,
    pub scroll: f32,
    pub accent: Color,
}
/// The window properties that the cache works with.
#[derive(Clone, Copy)]
pub struct PageSource {
    pub state: fn() -> PageSlideState,
    /// Shows only this page at rest. -1 restores normal layout and hit testing.
    pub capture: fn(i32),
    /// `None` for all pages but the menu: their pictures are not kept.
    pub look: fn(i32) -> Option<MenuLook>,
}

/// A snapshot of the page that moves is refreshed this often, for its own animations.
const REFRESH_US: i64 = 30_000;
/// How far the first frame of a slide is into the animation.
const FIRST_STEP_US: i64 = 16_000;

pub struct PageCache {
    source: PageSource,
    width: usize,
    height: usize,
    /// Two images, one after the other.
    storage: Option<Buffer>,
    /// Which half of `storage` holds the outgoing page.
    swapped: bool,
    failed: bool,
    /// The outgoing image is a copy of what the panel shows.
    origin_valid: bool,
    refresh_origin: bool,
    pub composing: bool,
    suppressed: bool,
    /// Pages have moved in ordinary frames, so there is no picture of the page at rest.
    moved: bool,
    origin_page: i32,
    /// How the origin looked when it was drawn last.
    origin_look: Option<MenuLook>,
    /// How the outgoing image looks during a slide, if it is worth keeping.
    outgoing_look: Option<MenuLook>,
    /// The incoming image still shows the menu from the slide before, with this look.
    kept: Option<MenuLook>,
    /// The incoming image is that kept picture.
    reused: bool,
    captured_page: i32,
    composed_from: i32,
    composed_to: i32,
    updated_us: i64,
}
/// Keeps ordinary frames as the outgoing image of the next page change.
pub struct Mirror {
    pub on: bool,
    pixels: usize,
}
impl PageCache {
    pub fn new(source: PageSource, width: usize, height: usize) -> Self {
        PageCache {
            source,
            width,
            height,
            storage: None,
            swapped: false,
            failed: false,
            origin_valid: false,
            refresh_origin: true,
            composing: false,
            suppressed: false,
            moved: false,
            origin_page: -1,
            origin_look: None,
            outgoing_look: None,
            kept: None,
            reused: false,
            captured_page: -1,
            composed_from: -1,
            composed_to: -1,
            updated_us: 0,
        }
    }
    pub fn state(&self) -> PageSlideState {
        (self.source.state)()
    }
    /// The pages have come to rest: one full frame gives the picture for the next slide.
    pub(crate) fn wants_frame(&self, state: &PageSlideState) -> bool {
        self.moved && !state.moving
    }
    fn image_range(&self, image: usize) -> Range<usize> {
        let pixels = self.width * self.height;
        let half = (image ^ self.swapped as usize) * pixels;
        half..half + pixels
    }
    /// Image 0 is the outgoing page, image 1 the incoming one.
    fn image(&self, image: usize) -> &[Pixel] {
        let storage: &[Pixel] = bytemuck::cast_slice(self.storage.as_ref().expect("no page storage"));
        &storage[self.image_range(image)]
    }
    fn image_mut(&mut self, image: usize) -> &mut [Pixel] {
        let range = self.image_range(image);
        let storage: &mut [Pixel] = bytemuck::cast_slice_mut(self.storage.as_mut().expect("no page storage"));
        &mut storage[range]
    }
    fn select(&mut self, page: i32) {
        if self.captured_page != page {
            (self.source.capture)(page);
            self.captured_page = page;
        }
    }
    /// Goes back to ordinary rendering and repaints everything.
    pub(crate) fn reset(&mut self, window: &UiWindowAdapter) {
        self.select(-1);
        if self.composing {
            self.keep_outgoing();
        }
        self.composing = false;
        self.origin_valid = false;
        self.refresh_origin = true;
        window.repaint_all();
    }
    /// The outgoing image becomes the incoming one, for the way back.
    fn keep_outgoing(&mut self) {
        self.swapped = !self.swapped;
        self.kept = self.outgoing_look.take();
    }
    /// The images have the old rotation.
    pub(crate) fn rotated(&mut self) {
        self.kept = None;
    }
    /// Restores the live layout before a new touch is hit-tested.
    pub(crate) fn prepare_pointer(&mut self, window: &UiWindowAdapter) {
        if self.composing {
            self.reset(window);
            self.suppressed = true;
        }
    }
    /// Draws the whole page, also if nothing on it has changed since the last frame.
    fn capture(&mut self, window: &UiWindowAdapter, buffers: &mut ChunkBuffers, page: i32, image: usize) {
        window.renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        self.draw(window, buffers, page, image);
        window.renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
    }
    /// Draws the page again if something on it has changed. Rounded edges blend differently when only a part is
    /// repainted, so a change repaints the whole page.
    fn refresh(&mut self, window: &UiWindowAdapter, buffers: &mut ChunkBuffers, page: i32, image: usize) {
        window.set_full_alignment();
        self.draw(window, buffers, page, image);
        window.renderer.set_dirty_region_alignment(2, 2);
    }
    /// Draws into the image only what has changed since the last drawing.
    fn draw(&mut self, window: &UiWindowAdapter, buffers: &mut ChunkBuffers, page: i32, image: usize) {
        struct Capture<'a> {
            line: &'a mut [Pixel],
            image: &'a mut [Pixel],
            width: usize,
        }
        impl LineBufferProvider for Capture<'_> {
            type TargetPixel = Pixel;
            fn process_line(&mut self, y: usize, range: Range<usize>, render: impl FnOnce(&mut [Pixel])) {
                render(&mut self.line[range.clone()]);
                let start = y * self.width;
                self.image[start + range.start..start + range.end].copy_from_slice(&self.line[range]);
            }
        }
        self.select(page);
        let width = self.width;
        window.renderer.render_by_line(Capture { line: buffers.scratch(), image: self.image_mut(image), width });
    }
    /// Prepares the snapshots. True when this frame is composed from them; `state` is then current.
    /// Call it while no transfer is in progress.
    pub(crate) fn prepare(
        &mut self,
        state: &mut PageSlideState,
        window: &UiWindowAdapter,
        buffers: &mut ChunkBuffers,
    ) -> bool {
        if !state.available {
            // Dialogs, games and long operations need the memory too: try again after them.
            self.failed = false;
            self.moved = false;
            if self.storage.is_some() {
                self.reset(window);
                self.storage = None;
                self.kept = None;
            }
            return false;
        }
        if self.failed {
            return false;
        }
        if self.storage.is_none() {
            self.storage = Buffer::new(2 * self.width * self.height * size_of::<Pixel>(), Pool::Psram);
            if self.storage.is_none() {
                self.failed = true;
                pm_hal::logw!(TAG, "Page cache unavailable; retaining ordinary rendering");
                return false;
            }
            self.swapped = false;
            self.reset(window);
        }
        if !state.active {
            self.suppressed = false;
            if self.composing || self.wants_frame(state) {
                self.reset(window);
            }
            self.moved = state.moving;
            return false;
        }
        if self.suppressed || window.full_repaint_pending.get() {
            if self.composing {
                self.reset(window);
            }
            self.moved = true;
            return false;
        }
        if !self.composing || self.composed_from != state.outgoing || self.composed_to != state.current {
            let start = now_us();
            if self.composing && self.composed_to == state.outgoing {
                // The next change started early: the incoming page is now the outgoing one.
                self.keep_outgoing();
                self.outgoing_look = None;
            } else {
                self.outgoing_look = (self.source.look)(state.outgoing);
                if !self.origin_valid || self.origin_page != state.outgoing {
                    self.capture(window, buffers, state.outgoing, 0);
                } else if self.outgoing_look.is_some() {
                    if self.outgoing_look == self.origin_look {
                        // Only takes away the focus mark and the pressed look, which the menu does not have later.
                        self.draw(window, buffers, state.outgoing, 0);
                    } else {
                        self.outgoing_look = None;
                    }
                }
            }
            let kept = self.kept.take();
            self.reused = kept.is_some() && kept == (self.source.look)(state.current);
            if self.reused {
                self.select(state.current);
            } else {
                INCOMING_PAGES_DRAWN.fetch_add(1, SeqCst);
                self.capture(window, buffers, state.current, 1);
            }
            self.composed_from = state.outgoing;
            self.composed_to = state.current;
            self.composing = true;
            self.updated_us = now_us();
            // The snapshots took time. Without them in the clock, the slide does not start with a jump.
            hold_clock(((now_us() - start - FIRST_STEP_US).max(0) / 1000) as u32);
            update_timers_and_animations();
            *state = self.state();
            if !state.active
                || !state.available
                || state.current != self.composed_to
                || state.outgoing != self.composed_from
            {
                self.reset(window);
                return false;
            }
        } else if !state.menu_closes && !self.reused && now_us() - self.updated_us >= REFRESH_US {
            // Not the stats page: it changes all the time during a ride, and drawing it takes two frames.
            self.refresh(window, buffers, state.current, 1);
            self.updated_us = now_us();
        }
        true
    }
    pub fn compose_row(&self, row: &mut [Pixel], y: usize, state: &PageSlideState, rotation: RenderingRotation) {
        let (outgoing_y, incoming_y) = if state.menu_closes { (state.menu_y, 0.0) } else { (0.0, state.menu_y) };
        let mut images = [self.image(0), self.image(1)];
        let mut offsets = [
            native_page_offset(rotation, state.outgoing_x, outgoing_y),
            native_page_offset(rotation, state.incoming_x, incoming_y),
        ];
        if state.menu_closes {
            // The menu is always on top.
            images.swap(0, 1);
            offsets.swap(0, 1);
        }
        compose_page_row(row, y, self.width, self.height, images, offsets, Pixel::from(state.background));
    }
    /// Before an ordinary frame: should its lines be copied into the outgoing image?
    pub fn start_mirror(&mut self, composing: bool, state: &PageSlideState) -> Mirror {
        if !state.available || state.moving || self.origin_page != state.current {
            self.origin_valid = false;
        }
        let on = !composing
            && !state.moving
            && self.storage.is_some()
            && state.available
            && (self.refresh_origin || self.origin_valid);
        Mirror { on, pixels: 0 }
    }
    pub fn mirror_line(&mut self, mirror: &mut Mirror, y: usize, x0: usize, row: &[Pixel]) {
        mirror.pixels += row.len();
        if !self.refresh_origin && mirror.pixels > self.width * self.height / 2 {
            // Copying to PSRAM costs more than one capture later.
            mirror.on = false;
            self.origin_valid = false;
        } else {
            let start = y * self.width + x0;
            self.image_mut(0)[start..start + row.len()].copy_from_slice(row);
        }
    }
    /// After an ordinary frame.
    pub fn finish_mirror(&mut self, mirror: &Mirror, state: &PageSlideState) {
        if mirror.on && self.refresh_origin && mirror.pixels == self.width * self.height {
            self.origin_valid = true;
            self.origin_page = state.current;
        }
        self.refresh_origin = false;
        if self.origin_valid {
            self.origin_look = (self.source.look)(self.origin_page);
        }
    }
}
