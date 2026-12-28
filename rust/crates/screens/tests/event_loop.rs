//! The event queue and the test window itself.
use pm_screens::{
    display::event_loop::{fake::Ui, invoke_from_event_loop},
    ui::slint_window::*,
};
use pm_ui::Screen;
use std::sync::Mutex;

#[test]
fn events_run_in_order_on_the_ui_task_only() {
    let _g = pm_hal::fake::start();
    static LOG: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    LOG.lock().unwrap().clear();
    assert!(!ui_display_ready() && !ui_window_exists() && get_slint_window().is_none());
    invoke_from_event_loop(|| LOG.lock().unwrap().push(-1)); // Dropped: no UI yet
    let ui = Ui::new();
    assert!(ui_display_ready() && ui_window_exists() && get_slint_window().is_some());
    std::thread::spawn(|| {
        assert!(get_slint_window().is_none() && ui_window_exists());
        for i in 0..3 {
            invoke_from_event_loop(move || {
                assert!(on_ui_task());
                LOG.lock().unwrap().push(i);
                if i == 0 {
                    invoke_from_event_loop(|| LOG.lock().unwrap().push(10));
                }
            });
        }
        pm_ui::slint::invoke_from_event_loop(|| LOG.lock().unwrap().push(3)).unwrap();
    })
    .join()
    .unwrap();
    assert!(LOG.lock().unwrap().is_empty());
    ui.run_pending();
    assert_eq!(*LOG.lock().unwrap(), [0, 1, 2, 3, 10]);
    drop(ui);
    assert!(!ui_display_ready() && !ui_window_exists() && get_slint_window().is_none());
}

#[test]
fn screens_render_and_slide_with_the_manual_clock() {
    let _g = pm_hal::fake::start();
    let ui = Ui::new();
    let state = ui.state();
    state.set_screen(Screen::Menu);
    ui.advance_ms(1000);
    let menu = ui.render();
    assert_eq!((menu.width, menu.height), (pm_board::HOR_RES as usize, pm_board::VER_RES as usize));
    assert!(menu.pixels.iter().any(|p| p.r > 200), "text must be visible");
    assert!(menu.differences(&ui.render()) == 0);
    state.set_screen(Screen::About);
    ui.advance_ms(100);
    let sliding = ui.render();
    ui.advance_ms(400);
    let about = ui.render();
    assert!(menu.differences(&about) > 0 && sliding.differences(&about) > 0 && sliding.differences(&menu) > 0);
}
