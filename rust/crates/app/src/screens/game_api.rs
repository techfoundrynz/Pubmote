//! The `game` table of the Lua games: drawing, sound, haptics, score and input.
//! Part of `firmware/src/screens/game_screen.cpp`; see `docs/installable-games.md`.
use super::ui_access::global;
use crate::{
    haptic::haptic_patterns::HapticFeedbackPattern,
    modules::{settings_state::settings_get_device, settings_types::StartupSound},
    remote::{
        buzzer::{BuzzerNote, buzzer_play_sequence, buzzer_set_tone, buzzer_stop},
        haptic::haptic_vibrate,
        input_router::{INPUT_ONCE, InputRepeat},
    },
    ui::{slint_window::get_slint_window, ui_local::ui_local},
};
use alloc::{boxed::Box, rc::Rc, string::String, vec::Vec};
use core::{
    cell::{RefCell, UnsafeCell},
    ffi::CStr,
    ops::Range,
};
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags::*};
use pm_lua::{Args, Failure, Function, Type};
use pm_ui::{
    GameDraw, GameLabel, GamePosition, Theme,
    slint::{Color, ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel},
};

const MAX_COMMANDS: usize = 512;
const MAX_NOTES: usize = 128;
const MAX_TEXTURES: usize = 16;
const TEXTURE_BUDGET: usize = 256 * 1024;
const MAX_LABELS: usize = 16;
const MAX_TEXT: usize = 96;

/// What a running game has asked for.
pub(super) struct Host {
    /// Only `draw` may draw.
    pub drawing: bool,
    pub frame: Vec<GameDraw>,
    pub model: Rc<VecModel<GameDraw>>,
    pub positions: Rc<VecModel<GamePosition>>,
    pub best_score: u32,
    pub repeat: InputRepeat,
    textures: [Image; MAX_TEXTURES],
    texture_bytes: usize,
    /// Label texts of the current `column` call. Kept to avoid allocations.
    texts: String,
}
impl Default for Host {
    fn default() -> Host {
        Host {
            drawing: false,
            frame: Vec::with_capacity(MAX_COMMANDS),
            model: Default::default(),
            positions: Default::default(),
            best_score: 0,
            repeat: INPUT_ONCE,
            textures: Default::default(),
            texture_bytes: 0,
            texts: String::new(),
        }
    }
}
impl Host {
    fn check_drawing(&self) -> Result<(), Failure> {
        if !self.drawing || self.frame.len() >= MAX_COMMANDS {
            return Err(Failure::Message(c"Drawing budget exceeded"));
        }
        Ok(())
    }
}
ui_local! { static HOST: RefCell<Host> = RefCell::default(); }
/// Gives access to the host state. It outlives the VM: the displayed rows stay
/// through Slint's exit animation, and the score is saved on exit.
pub(super) fn host<R>(f: impl FnOnce(&mut Host) -> R) -> R {
    HOST.with(|host| f(&mut host.borrow_mut()))
}

pub(super) const API: &[(&CStr, Function)] = &[
    (c"rect", draw_rect),
    (c"text", draw_text),
    (c"tone", tone),
    (c"haptic", vibrate),
    (c"save_score", save_score),
    (c"repeat_input", repeat_input),
    (c"random", random_below),
    (c"sequence", sequence),
    (c"screen", screen_info),
    (c"texture", texture),
    (c"sprite", sprite),
    (c"column", column),
    (c"exit", exit_button),
];

fn check(ok: bool, arg: i32, text: &'static CStr) -> Result<(), Failure> {
    if ok { Ok(()) } else { Err(Failure::Argument(arg, text)) }
}
fn bounded_int(args: &Args, arg: i32, low: i32, high: i32) -> Result<i32, Failure> {
    let value = args.integer(arg)?;
    check((low..=high).contains(&value), arg, c"out of range")?;
    Ok(value)
}
fn coordinate(args: &Args, arg: i32) -> Result<f32, Failure> {
    let value = args.number(arg)?;
    check(value.is_finite() && (-200.0..=300.0).contains(&value), arg, c"invalid coordinate")?;
    Ok(value)
}
/// Arguments 1 to 4 or 2 to 5: x, y, width, height.
fn rectangle(args: &Args, first: i32) -> Result<GameDraw, Failure> {
    Ok(GameDraw {
        x: coordinate(args, first)?,
        y: coordinate(args, first + 1)?,
        w: coordinate(args, first + 2)?,
        h: coordinate(args, first + 3)?,
        ..Default::default()
    })
}
fn rgb(color: i32) -> Color {
    argb(255, color)
}
fn argb(alpha: u8, color: i32) -> Color {
    let [_, r, g, b] = color.to_be_bytes();
    Color::from_argb_u8(alpha, r, g, b)
}

fn draw_rect(args: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        host.check_drawing()?;
        let mut cmd = rectangle(args, 1)?;
        let color = bounded_int(args, 5, 0, 0xffffff)?;
        let top = args.top();
        cmd.radius = if top >= 6 { coordinate(args, 6)? } else { 0.0 };
        cmd.border = if top >= 7 { coordinate(args, 7)? } else { 0.0 };
        let edge = if top >= 8 { bounded_int(args, 8, 0, 0xffffff)? } else { 0 };
        let alpha = if top >= 9 { bounded_int(args, 9, 0, 255)? } else { 255 };
        check(cmd.w >= 0.0 && cmd.h >= 0.0 && cmd.radius >= 0.0, 3, c"negative size")?;
        cmd.color = argb(alpha as u8, color);
        cmd.edge = argb(if cmd.border > 0.0 { 255 } else { 0 }, edge);
        host.frame.push(cmd);
        Ok(0)
    })
}

fn draw_text(args: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        host.check_drawing()?;
        let mut cmd = GameDraw {
            kind: 1,
            x: coordinate(args, 1)?,
            y: coordinate(args, 2)?,
            w: coordinate(args, 3)?,
            ..Default::default()
        };
        cmd.text = args.text(4, |text| {
            check(text.len() <= MAX_TEXT && !text.contains(&0), 4, c"text too long")?;
            Ok(String::from_utf8_lossy(text).as_ref().into())
        })?;
        cmd.color = rgb(bounded_int(args, 5, 0, 0xffffff)?);
        cmd.font = bounded_int(args, 6, 8, 28)?;
        cmd.h = if args.top() >= 7 { coordinate(args, 7)? } else { 8.0 };
        // A missing argument is false.
        cmd.mono = args.boolean(8);
        cmd.bold = args.boolean(9);
        host.frame.push(cmd);
        Ok(0)
    })
}

fn sound_enabled() -> bool {
    settings_get_device().startup_sound != StartupSound::Disabled
}

fn tone(args: &mut Args) -> Result<usize, Failure> {
    let hz = bounded_int(args, 1, 0, 4000)?;
    let ms = bounded_int(args, 2, 0, 1000)?;
    if sound_enabled() {
        buzzer_set_tone(hz as u16, ms);
    }
    Ok(0)
}

fn vibrate(args: &mut Args) -> Result<usize, Failure> {
    use HapticFeedbackPattern::*;
    let pattern = bounded_int(args, 1, 0, 5)?;
    haptic_vibrate([SingleClick, DoubleClick, TripleClick, SoftBump, SoftBuzz, StrongBuzz][pattern as usize]);
    Ok(0)
}

fn random_below(args: &mut Args) -> Result<usize, Failure> {
    let limit = bounded_int(args, 1, 1, 1_000_000)?;
    args.push_integer((pm_hal::system::random() % limit as u32) as i32);
    Ok(1)
}

/// Persistent storage for the buzzer, which plays the notes after `sequence` returns.
struct Notes(UnsafeCell<[BuzzerNote; MAX_NOTES]>);
// SAFETY: see `sequence`, the only user.
unsafe impl Sync for Notes {}
static NOTES: Notes = Notes(UnsafeCell::new([BuzzerNote { frequency: 0, duration_ms: 0 }; MAX_NOTES]));

fn sequence(args: &mut Args) -> Result<usize, Failure> {
    args.check_table(1)?;
    let count = args.raw_len(1) as usize;
    check((1..=MAX_NOTES).contains(&count), 1, c"invalid sequence length")?;
    // Stop playback before replacing its persistent backing storage.
    buzzer_stop();
    let mut notes = [BuzzerNote { frequency: 0, duration_ms: 0 }; MAX_NOTES];
    for (i, note) in notes[..count].iter_mut().enumerate() {
        args.push_element(1, i as i32 + 1);
        args.check_table(-1)?;
        args.push_element(-1, 1);
        note.frequency = bounded_int(args, args.top(), 0, 4000)? as u16;
        args.pop(1);
        args.push_element(-1, 2);
        note.duration_ms = bounded_int(args, args.top(), 1, 1000)? as u16;
        args.pop(2);
    }
    if sound_enabled() {
        let repeat = args.boolean(2);
        // SAFETY: games run on the UI task only, and `buzzer_stop` has ended the
        // buzzer's use of an earlier sequence, so nothing else reads or writes the
        // storage now.
        let notes = unsafe {
            (*NOTES.0.get())[..count].copy_from_slice(&notes[..count]);
            core::slice::from_raw_parts(NOTES.0.get().cast(), count)
        };
        buzzer_play_sequence(notes, repeat);
    }
    Ok(0)
}

fn screen_info(args: &mut Args) -> Result<usize, Failure> {
    let Some(ui) = get_slint_window() else { return Err(Failure::Message(c"Game is not running")) };
    let theme = ui.global::<Theme>();
    args.push_number(theme.get_panel_width());
    args.push_number(theme.get_panel_height());
    args.push_boolean(theme.get_is_square_mode());
    global(|state| {
        args.push_boolean(state.get_joystick_supported());
        args.push_boolean(state.get_button_supported());
    });
    Ok(5)
}

/// Decodes as `mbedtls_base64_decode`: line ends are allowed, padding is required.
fn base64_decode(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut digits, mut padding, mut space) = (0u32, 0usize, 0usize, false);
    for (i, &byte) in text.iter().enumerate() {
        let value = match byte {
            b' ' => {
                space = true;
                continue;
            }
            b'\r' if text.get(i + 1) == Some(&b'\n') => {
                space = false;
                continue;
            }
            b'\n' => {
                space = false;
                continue;
            }
            // A space inside a line is an error.
            _ if space => return None,
            b'=' if padding < 2 => {
                padding += 1;
                continue;
            }
            _ if padding > 0 => return None,
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        digits += 1;
        if digits % 4 == 0 {
            out.extend_from_slice(&bits.to_be_bytes()[1..]);
        }
    }
    if (digits + padding) % 4 != 0 {
        return None;
    }
    match digits % 4 {
        0 => {}
        2 => out.push((bits >> 4) as u8),
        3 => out.extend_from_slice(&[(bits >> 10) as u8, (bits >> 2) as u8]),
        _ => return None,
    }
    Some(out)
}

fn texture(args: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        let id = bounded_int(args, 1, 0, 15)? as usize;
        let w = bounded_int(args, 2, 1, 256)? as u32;
        let h = bounded_int(args, 3, 1, 256)? as u32;
        let size = (w * h * 4) as usize;
        let compressed = args.text(4, |encoded| {
            check(
                !host.drawing
                    && host.texture_bytes + size <= TEXTURE_BUDGET
                    && encoded.len() <= 32768
                    && encoded.len() % 4 == 0,
                4,
                c"texture budget exceeded",
            )?;
            base64_decode(encoded).ok_or(Failure::Message(c"invalid texture encoding"))
        })?;
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
        // About 11 KB, too much for the UI task's stack.
        let mut inflater = Box::<DecompressorOxide>::default();
        let (status, _, written) = decompress(
            &mut inflater,
            &compressed,
            pixels.make_mut_bytes(),
            0,
            TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        if status != miniz_oxide::inflate::TINFLStatus::Done || written != size {
            return Err(Failure::Message(c"invalid texture data"));
        }
        host.textures[id] = Image::from_rgba8(pixels);
        host.texture_bytes += size;
        Ok(0)
    })
}

fn sprite(args: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        let id = bounded_int(args, 1, 0, 15)? as usize;
        let mut cmd = rectangle(args, 2)?;
        host.check_drawing()?;
        cmd.kind = 2;
        cmd.color = if args.is_none_or_nil(6) { argb(0, 0) } else { rgb(bounded_int(args, 6, 0, 0xffffff)?) };
        cmd.image = host.textures[id].clone();
        host.frame.push(cmd);
        Ok(0)
    })
}

/// One label of `column`, before it becomes a Slint value.
#[derive(Clone, Default)]
struct LabelData {
    text: Range<usize>,
    font: i32,
    color: i32,
    mono: bool,
    bold: bool,
    wrap: bool,
    height: f32,
    cell: f32,
    cells: [i32; 16],
}
fn cell_color(color: i32) -> Color {
    argb(if color != 0 { 255 } else { 0 }, color)
}
impl LabelData {
    /// Reads the table on top of the stack.
    fn read(args: &mut Args, texts: &mut String) -> Result<LabelData, Failure> {
        let mut label = LabelData::default();
        args.check_table(-1)?;
        args.push_element(-1, 1);
        label.text = args.text(-1, |text| {
            check(text.len() <= MAX_TEXT, 7, c"label too long")?;
            let start = texts.len();
            // The C++ firmware uses it as a C string.
            let text = text.split(|byte| *byte == 0).next().unwrap_or_default();
            texts.push_str(&String::from_utf8_lossy(text));
            Ok(start..texts.len())
        })?;
        args.pop(1);
        args.push_element(-1, 2);
        label.font = bounded_int(args, args.top(), 8, 28)?;
        args.pop(1);
        args.push_element(-1, 3);
        label.color = bounded_int(args, args.top(), 0, 0xffffff)?;
        args.pop(1);
        args.push_element(-1, 4);
        label.mono = args.boolean(-1);
        args.pop(1);
        args.push_element(-1, 5);
        label.bold = args.boolean(-1);
        args.pop(1);
        args.push_element(-1, 6);
        label.height = if args.kind(-1) == Type::Nil { -1.0 } else { coordinate(args, args.top())? };
        args.pop(1);
        args.push_element(-1, 7);
        if args.kind(-1) == Type::Table {
            for (j, cell) in label.cells.iter_mut().enumerate() {
                args.push_element(-1, j as i32 + 1);
                *cell = bounded_int(args, args.top(), 0, 0xffffff)?;
                args.pop(1);
            }
        }
        args.pop(1);
        args.push_element(-1, 8);
        label.cell = if args.kind(-1) == Type::Nil { 0.0 } else { coordinate(args, args.top())? };
        args.pop(1);
        args.push_element(-1, 9);
        label.wrap = args.boolean(-1);
        args.pop(1);
        Ok(label)
    }
    fn matches(&self, old: &GameLabel, text: &str) -> bool {
        old.text == text
            && old.font == self.font
            && old.color == rgb(self.color)
            && old.mono == self.mono
            && old.bold == self.bold
            && old.height == self.height
            && old.cell == self.cell
            && old.wrap == self.wrap
            && (self.cell <= 0.0
                || old.cells.row_count() == self.cells.len()
                    && self.cells.iter().enumerate().all(|(j, c)| old.cells.row_data(j) == Some(cell_color(*c))))
    }
    fn build(&self, text: &str) -> GameLabel {
        GameLabel {
            text: text.into(),
            font: self.font,
            mono: self.mono,
            bold: self.bold,
            height: self.height,
            color: rgb(self.color),
            cell: self.cell,
            wrap: self.wrap,
            cells: if self.cell > 0.0 {
                self.cells.map(cell_color).as_slice().into()
            } else {
                Default::default()
            },
        }
    }
}

fn column(args: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        host.check_drawing()?;
        let mut cmd = rectangle(args, 1)?;
        cmd.kind = 3;
        cmd.spacing = coordinate(args, 5)?;
        cmd.pad_bottom = coordinate(args, 6)?;
        args.check_table(7)?;
        let count = args.raw_len(7) as usize;
        check(count <= MAX_LABELS, 7, c"too many labels")?;
        let mut labels = [const { None }; MAX_LABELS];
        host.texts.clear();
        for (i, label) in labels[..count].iter_mut().enumerate() {
            args.push_element(7, i as i32 + 1);
            *label = Some(LabelData::read(args, &mut host.texts)?);
            args.pop(1);
        }
        let texts = &host.texts;
        let labels = || labels.iter().flatten().map(|label| (label, &texts[label.text.clone()]));

        // Reuse nested label/preview models when their content is unchanged. Pointer
        // identity then makes the outer command comparable without dirtying layouts.
        let cached = host.model.row_data(host.frame.len()).filter(|old| {
            old.kind == 3
                && old.labels.row_count() == count
                && labels()
                    .enumerate()
                    .all(|(i, (label, text))| old.labels.row_data(i).is_some_and(|old| label.matches(&old, text)))
        });
        cmd.labels = match cached {
            Some(old) => old.labels,
            None => {
                let rows: Vec<GameLabel> = labels().map(|(label, text)| label.build(text)).collect();
                ModelRc::from(Rc::new(VecModel::from(rows)))
            }
        };
        host.frame.push(cmd);
        Ok(0)
    })
}

/// The firmware draws the button and handles its touch.
fn exit_button(args: &mut Args) -> Result<usize, Failure> {
    host(|host| {
        let mut cmd = rectangle(args, 1)?;
        host.check_drawing()?;
        cmd.kind = 4;
        host.frame.push(cmd);
        Ok(0)
    })
}

fn save_score(args: &mut Args) -> Result<usize, Failure> {
    let value = bounded_int(args, 1, 0, 1_000_000_000)? as u32;
    // Writes happen once on exit, never in a game callback or frame loop.
    host(|host| {
        host.best_score = host.best_score.max(value);
        Ok(0)
    })
}

fn repeat_input(args: &mut Args) -> Result<usize, Failure> {
    let delay = bounded_int(args, 1, 0, 1000)?;
    let interval = bounded_int(args, 2, 0, 1000)?;
    check(interval == 0 || interval >= 30, 2, c"repeat interval too short")?;
    host(|host| {
        host.repeat = InputRepeat { delay_ms: delay as u16, interval_ms: interval as u16 };
        Ok(0)
    })
}

fn same_style(a: &GameDraw, b: &GameDraw) -> bool {
    a.kind == b.kind
        && match a.kind {
            0 => a.color == b.color && a.radius == b.radius && a.border == b.border && a.edge == b.edge,
            1 => a.text == b.text && a.color == b.color && a.font == b.font && a.mono == b.mono && a.bold == b.bold,
            2 => a.image == b.image && a.color == b.color,
            3 => a.labels == b.labels && a.spacing == b.spacing && a.pad_bottom == b.pad_bottom,
            4 => true,
            _ => false,
        }
}

/// Shows the finished frame. A row_changed notification invalidates every
/// binding that reads the row, including static full-screen backgrounds. Only
/// notify real changes.
pub(super) fn show_frame(host: &Host) {
    let Host { frame, model, positions, .. } = host;
    for (i, cmd) in frame.iter().enumerate() {
        let position = GamePosition { x: cmd.x, y: cmd.y, w: cmd.w, h: cmd.h };
        match positions.row_data(i) {
            None => positions.push(position),
            Some(old) if old != position => positions.set_row_data(i, position),
            _ => {}
        }
        match model.row_data(i) {
            None => model.push(cmd.clone()),
            Some(old) if !same_style(&old, cmd) => model.set_row_data(i, cmd.clone()),
            _ => {}
        }
    }
    while model.row_count() > frame.len() {
        model.remove(model.row_count() - 1);
    }
    while positions.row_count() > frame.len() {
        positions.remove(positions.row_count() - 1);
    }
}
