use alloc::boxed::Box;
use pm_hal::EspResult;
pub type SessionDone = Box<dyn FnOnce(EspResult) + Send>;
pub type SessionWork = Box<dyn FnOnce() -> EspResult + Send>;
/// Reserves the internal worker stack before the board transport starts.
pub fn radio_session_init() -> EspResult { todo!() }
/// Callbacks run on the radio worker. `end` also recovers a half-failed begin.
pub fn radio_session_begin(_done: Option<SessionDone>) -> EspResult { todo!() }
pub fn radio_session_end(_done: Option<SessionDone>) -> EspResult { todo!() }
/// Run through `radio_session_run`. See the C header.
pub fn radio_session_reset_settings() -> EspResult { todo!() }
/// Serializes maintenance work on one internal stack (safe for flash writes).
pub fn radio_session_run(_work: SessionWork, _done: Option<SessionDone>) -> EspResult { todo!() }
