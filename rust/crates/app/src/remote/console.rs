pub fn console_init() { todo!() }
pub fn console_poll_usb() { todo!() }
/// One console command. The handler gets argv (argv[0] is the name) and returns
/// the exit code, as with `esp_console_cmd_register`.
pub struct Command {
    pub command: &'static str,
    pub help: Option<&'static str>,
    pub hint: Option<&'static str>,
    pub func: fn(&[&str]) -> i32,
}
/// Commands are listed by `help` in registration order as ESP-IDF does.
pub fn console_register(_command: Command) { todo!() }
