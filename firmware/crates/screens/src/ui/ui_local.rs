//! State that only the UI task may touch.
//!
//! `ui_local!` has the syntax and the `with` method of `std::thread_local!`. On
//! the host it is exactly that, so every test thread has its own UI. On the
//! device it is one plain static; `with` checks that the UI task is calling.
#[cfg(not(target_os = "none"))]
macro_rules! ui_local {
    ($($(#[$a:meta])* $v:vis static $n:ident: $t:ty = $init:expr;)*) => {
        std::thread_local! { $($(#[$a])* $v static $n: $t = $init;)* }
    };
}
#[cfg(target_os = "none")]
macro_rules! ui_local {
    ($($(#[$a:meta])* $v:vis static $n:ident: $t:ty = $init:expr;)*) => {
        $($(#[$a])* $v static $n: $crate::ui::ui_local::UiLocal<$t> = $crate::ui::ui_local::UiLocal::new(|| $init);)*
    };
}
pub(crate) use ui_local;

/// The device version of a `ui_local!` variable. Created on first use.
pub struct UiLocal<T> {
    value: core::cell::OnceCell<T>,
    init: fn() -> T,
}
// SAFETY: `with` is the only access and it panics on every task but the UI task.
unsafe impl<T> Sync for UiLocal<T> {}
impl<T> UiLocal<T> {
    pub const fn new(init: fn() -> T) -> Self {
        UiLocal { value: core::cell::OnceCell::new(), init }
    }
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        assert!(crate::ui::slint_window::on_ui_task(), "UI state used outside the UI task");
        f(self.value.get_or_init(self.init))
    }
}
