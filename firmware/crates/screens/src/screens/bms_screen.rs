//! The BMS page. It only shows what the board says.
use crate::{screens::ui_access::global, ui::ui_local::ui_local};
use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::Cell;
use pm_control::bms::*;
use pm_core::{
    cformat::{Text, Value, printf},
    control::bms::{BMS_CELL_UNKNOWN, BmsView},
    conversion_utils::convert_c_to_f,
    protocol::{BMS_UNKNOWN, bms::*},
};
use pm_services::powermanagement::board_is_running;
use pm_settings::{state::settings_get_device, types::TempUnits};
use pm_ui::{
    BmsCell, BmsRow,
    slint::{Model, ModelRc, VecModel},
};

/// The bars of the cells show at least this range, so that a good pack has bars of about the same length.
const LEAST_RANGE_MV: f32 = 200.0;

#[derive(Clone, Copy, PartialEq)]
struct Shown {
    view: Option<BmsView>,
    fahrenheit: bool,
    riding: bool,
}
ui_local! {
    static SHOWN: Cell<Option<Shown>> = Cell::new(None);
    static ROWS: Rc<VecModel<BmsRow>> = Rc::new(VecModel::default());
    static CELLS: Rc<VecModel<BmsCell>> = Rc::new(VecModel::default());
}

/// Only changed rows are drawn again.
fn show<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: impl Iterator<Item = T>) {
    let mut count = 0;
    for row in rows {
        match model.row_data(count) {
            Some(old) if old == row => {}
            Some(_) => model.set_row_data(count, row),
            None => model.push(row),
        }
        count += 1;
    }
    while model.row_count() > count {
        model.remove(model.row_count() - 1);
    }
}

fn float(format: &str, value: f32) -> Text<16> {
    printf(format, Value::Float(value.into()))
}
fn cell_warning(millivolts: i16) -> bool {
    !(2700..=4300).contains(&millivolts)
}
/// All faults, one in each line.
fn faults(flags: u8) -> String {
    let faults = [(TEMPERATURE_FAULT, "Too hot or cold !"), (EMPTY, "Empty !"), (OVERCHARGED, "Overcharged !")];
    let faults: Vec<_> = faults.into_iter().filter(|(flag, _)| flags & flag != 0).map(|(_, text)| text).collect();
    faults.join("\n")
}
/// In mV. `None` for a cell that the board has not sent yet.
fn known_cells(view: &BmsView) -> impl Iterator<Item = Option<u16>> {
    let cells = &view.cells[..view.summary.cells.into()];
    cells.iter().map(|cell| Some(cell & 0x7FFF).filter(|mv| *mv != BMS_CELL_UNKNOWN))
}
/// The first one of each. `None` while some cells are unknown, and if all are equal.
fn lowest_and_highest(view: &BmsView) -> (Option<usize>, Option<usize>) {
    let cells = || known_cells(view);
    let (low, high) = (cells().min().flatten(), cells().max().flatten());
    let place = |wanted| cells().position(|cell| cell == wanted).filter(|_| low.is_some() && low != high);
    (place(low), place(high))
}
fn rows(shown: &Shown, view: &BmsView) -> [BmsRow; 7] {
    let bms = view.summary;
    let has = |flag| bms.flags & flag != 0;
    let row = |label: &str, value: &str, warning| BmsRow { label: label.into(), value: value.into(), warning };
    let volts = |millivolts: i16| float("%.3f V", f32::from(millivolts) / 1000.0);
    let temperature = |celsius: i8| match (celsius, shown.fahrenheit) {
        (BMS_UNKNOWN, _) => Text::new(format_args!("-")),
        (_, false) => Text::new(format_args!("{celsius} C")),
        (_, true) => float("%.0f F", convert_c_to_f(celsius.into())),
    };
    let charging = has(CURRENT_KNOWN) && bms.current < 0;
    let current = f32::from(bms.current.unsigned_abs()) / 10.0;
    let current = if has(CURRENT_KNOWN) { float("%.1f A", current) } else { Text::new(format_args!("-")) };
    let difference = i32::from(bms.highest) - i32::from(bms.lowest);
    let hottest = bms.cell_temperature;
    let (lowest, highest) = lowest_and_highest(view);
    // With its number, once all cells are known.
    let label = |text: &str, cell: Option<usize>| cell.map_or(text.into(), |i| alloc::format!("{text} {}", i + 1));
    [
        row(&label("Lowest cell", lowest), &volts(bms.lowest), cell_warning(bms.lowest)),
        row(&label("Highest cell", highest), &volts(bms.highest), cell_warning(bms.highest)),
        row("Difference", &Text::<16>::new(format_args!("{difference} mV")), difference > 200 && !shown.riding),
        row(if charging { "Charging" } else { "Current" }, &current, false),
        row("Hottest cell", &temperature(hottest), hottest != BMS_UNKNOWN && !(0..=45).contains(&hottest)),
        row("BMS temperature", &temperature(bms.temperature), bms.temperature > 60),
        row("Balancing", if has(BALANCING) { "Yes" } else { "No" }, false),
    ]
}
fn cells(view: &BmsView) -> impl Iterator<Item = BmsCell> {
    let (lowest, highest) = lowest_and_highest(view);
    let known = || known_cells(view).flatten();
    let (low, high) = (known().min().unwrap_or(0), known().max().unwrap_or(0));
    let range = f32::from(high - low) * 1.25;
    let range = range.max(LEAST_RANGE_MV);
    let cells = &view.cells[..view.summary.cells.into()];
    known_cells(view).zip(cells).enumerate().map(move |(i, (millivolts, raw))| BmsCell {
        voltage: millivolts.map_or(-1.0, |mv| f32::from(mv) / 1000.0),
        level: millivolts.map_or(0.0, |mv| 0.5 + (f32::from(mv) - f32::from(low + high) / 2.0) / range),
        lowest: lowest == Some(i),
        highest: highest == Some(i),
        balancing: millivolts.is_some() && raw >> 15 != 0,
        warning: millivolts.is_some_and(|mv| cell_warning(mv as i16)),
    })
}

/// Shows what is known.
pub fn handle_bms_refresh() {
    let shown = Shown {
        view: bms_view(),
        fahrenheit: settings_get_device().temp_units == TempUnits::Fahrenheit,
        riding: board_is_running(),
    };
    if SHOWN.with(|last| last.replace(Some(shown))) == Some(shown) {
        return;
    }
    global(|state| {
        let message = match shown.view {
            None => "No board connected",
            Some(view) if view.summary.cells == 0 => "No BMS found",
            Some(_) => "",
        };
        state.set_bms_message(message.into());
        let Some(view) = shown.view.filter(|_| message.is_empty()) else { return };
        state.set_bms_old(view.old);
        state.set_bms_charge(alloc::format!("{}%", view.summary.charge).into());
        state.set_bms_voltage((&*float("%.2f V", f32::from(view.summary.voltage) / 100.0)).into());
        state.set_bms_faults(faults(view.summary.flags).into());
        ROWS.with(|model| {
            show(model, rows(&shown, &view).into_iter());
            state.set_bms_rows(ModelRc::from(model.clone()));
        });
        CELLS.with(|model| {
            show(model, cells(&view));
            state.set_bms_cells(ModelRc::from(model.clone()));
        });
    });
}
