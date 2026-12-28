//! The display functions for the rest of the firmware.
pub use crate::display::{
    panel::{
        display_get_bl_level, display_get_hbm, display_off, display_set_bl_level, display_set_hbm, display_supports_hbm,
    },
    slint_display::{display_deinit, display_get_frame_count, display_init, display_prepare, display_set_rotation},
};
