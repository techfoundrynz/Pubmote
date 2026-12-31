//! What the control path tells the rest of the firmware. It never calls the UI or a service itself.
use pm_hal::sync::Critical;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PairingEvent {
    /// The code that the user compares with the one on the receiver.
    SecretReceived(u32),
    Completed,
    IncompatibleReceiver {
        version: u8,
        minimum: u8,
    },
}
/// Called on the `Control` executor, or by whoever changed the connection or the input pins. They must return at once.
#[derive(Clone, Copy)]
pub struct ControlEvents {
    /// The board sent valid telemetry, so the remote is in use.
    pub activity: fn(),
    pub pairing: fn(PairingEvent),
    /// The connection state is another one now.
    pub connection: fn(),
    /// The inputs run on other pins now.
    pub inputs_changed: fn(),
}
static LISTENER: Critical<Option<ControlEvents>> = Critical::new(None);

/// Call it once, before the radio starts.
pub fn control_set_listener(events: ControlEvents) {
    LISTENER.set(Some(events));
}
pub(crate) fn activity() {
    if let Some(events) = LISTENER.get() {
        (events.activity)();
    }
}
pub(crate) fn pairing(event: PairingEvent) {
    if let Some(events) = LISTENER.get() {
        (events.pairing)(event);
    }
}
pub(crate) fn connection() {
    if let Some(events) = LISTENER.get() {
        (events.connection)();
    }
}
pub(crate) fn inputs_changed() {
    if let Some(events) = LISTENER.get() {
        (events.inputs_changed)();
    }
}
