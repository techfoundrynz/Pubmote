//! Panel, touch and the Slint event loop.
pub mod chunks;
pub mod event_loop;
pub mod frames;
pub mod page_cache;
pub mod panel;
pub mod perf;
pub mod slint_display;
pub mod touch;
pub mod ui_loop;

pub use panel::{
    display_get_bl_level, display_get_hbm, display_off, display_set_bl_level, display_set_hbm, display_supports_hbm,
};
pub use slint_display::{display_get_frame_count, display_init, display_prepare, display_set_rotation};
