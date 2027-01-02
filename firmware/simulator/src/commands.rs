//! What the controls window, a script or a test can do to the simulated remote, one command in a line of text.
//!
//! ```text
//! speed 28            board telemetry: speed (km/h), battery (%), duty (0-100), vehicle (0-4)
//! remote-battery 40   battery of the remote (%), charge-current (mA), charging on|off, full, fault
//! board-lights ready  lights of the board: ready, none, refloat (sets their brightness), old (cannot answer)
//! board-lock on       lock of the board: on, off, moved, alarm, after-alarm, disabled (by other means), riding (refuses), old (cannot answer)
//! bms 20 3.90 0.04    BMS of the board: number of cells, middle voltage, highest minus lowest; old, off
//! rssi -70            signal strength (dBm), connected on|off, animate on|off, left-pad, right-pad on|off
//! stick 0.5 -1        x and y from -1 to 1; joystick-x and joystick-y set one axis
//! flick 0 1           moves the stick for a moment, as for one step in a menu
//! screen menu         goes to a screen, by its name in the controls window
//! touch 120 80        finger down or moved, release
//! button down|up      click, double-click, long-press; button2 and button3 only know down and up
//! tap 2               taps on the case; accel and gyro take three numbers
//! pair 1234           the board starts pairing with this code; accept, reject
//! screenshot a.png    writes what the panel shows
//! status              prints what the board knows of the remote
//! console settings    a line for the console of the firmware, which needs the option --console
//! wait 500            only in scripts: milliseconds until the next command
//! quit
//! ```
use crate::{devices::Charge, receiver::LIGHTS_READY};

#[derive(Clone, PartialEq, Debug)]
pub enum Command {
    Speed(f32),
    Battery(f32),
    Duty(f32),
    Vehicle(u8),
    /// Flags of the answer. `None`: an old version without an answer.
    BoardLights(Option<u8>),
    /// The state of the lock. `None`: as above.
    BoardLock(Option<u8>),
    /// Number of cells, voltage and spread. 0 cells: no BMS.
    Bms(usize, f32, f32),
    /// The board does not hear the BMS any more.
    BmsOld,
    RemoteBattery(f32),
    ChargeCurrent(f32),
    Charge(Charge),
    Rssi(i32),
    Connected(bool),
    Animate(bool),
    LeftPad(bool),
    RightPad(bool),
    StickX(f32),
    StickY(f32),
    Stick(f32, f32),
    Flick(f32, f32),
    Screen(String),
    Touch(u16, u16),
    Release,
    Button(bool),
    /// `button2` (0) or `button3` (1) of the board, if it has them.
    ExtraButton(usize, bool),
    /// Presses of the button, one after the other.
    Clicks(u8),
    LongPress,
    Tap(u8),
    Accel([f32; 3]),
    Gyro([f32; 3]),
    Pair(i32),
    FinishPairing(bool),
    Screenshot(String),
    Status,
    Console(String),
    Wait(u32),
    Quit,
}
impl Command {
    /// An empty line and one that starts with `#` give `None`.
    pub fn parse(line: &str) -> Result<Option<Command>, String> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(None);
        }
        let (name, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(n, r)| (n, r.trim()));
        let wrong = || format!("cannot understand \"{line}\"");
        let numbers = rest
            .split_whitespace()
            .map(|n| n.parse::<f32>().ok().filter(|n| n.is_finite()))
            .collect::<Option<Vec<_>>>();
        let number = || match numbers.as_deref() {
            Some(&[n]) => Ok(n),
            _ => Err(wrong()),
        };
        let three = || match numbers.as_deref() {
            Some(&[x, y, z]) => Ok([x, y, z]),
            _ => Err(wrong()),
        };
        let on = || match rest {
            "on" | "true" => Ok(true),
            "off" | "false" => Ok(false),
            _ => Err(wrong()),
        };
        Ok(Some(match name {
            "speed" => Command::Speed(number()?),
            "battery" => Command::Battery(number()?),
            "duty" => Command::Duty(number()?),
            "vehicle" => Command::Vehicle(number()? as u8),
            "board-lights" => Command::BoardLights(match rest {
                "ready" => Some(LIGHTS_READY),
                "none" => Some(0),
                "refloat" => Some(LIGHTS_READY | 16),
                "old" => None,
                _ => return Err(wrong()),
            }),
            "board-lock" => Command::BoardLock(match rest {
                "off" => Some(0),
                "on" => Some(1),
                "moved" => Some(2),
                "alarm" => Some(3),
                "disabled" => Some(4),
                "riding" => Some(6),
                "after-alarm" => Some(7),
                "old" => None,
                _ => return Err(wrong()),
            }),
            "bms" => match (rest, numbers.as_deref()) {
                ("old", _) => Command::BmsOld,
                ("off", _) => Command::Bms(0, 0.0, 0.0),
                (_, Some(&[cells, volts, spread])) if (1.0..=50.0).contains(&cells) => {
                    Command::Bms(cells as usize, volts, spread)
                }
                _ => return Err(wrong()),
            },
            "remote-battery" => Command::RemoteBattery(number()?),
            "charge-current" => Command::ChargeCurrent(number()?),
            "charging" => Command::Charge(if on()? { Charge::Charging } else { Charge::Unplugged }),
            "full" => Command::Charge(Charge::Full),
            "fault" => Command::Charge(Charge::Fault),
            "rssi" => Command::Rssi(number()? as i32),
            "connected" => Command::Connected(on()?),
            "animate" => Command::Animate(on()?),
            "left-pad" => Command::LeftPad(on()?),
            "right-pad" => Command::RightPad(on()?),
            "joystick-x" => Command::StickX(number()?),
            "joystick-y" => Command::StickY(number()?),
            "stick" | "flick" | "touch" => match numbers.as_deref() {
                Some(&[x, y]) if name == "stick" => Command::Stick(x, y),
                Some(&[x, y]) if name == "flick" => Command::Flick(x, y),
                Some(&[x, y]) => Command::Touch(x.max(0.0) as u16, y.max(0.0) as u16),
                _ => return Err(wrong()),
            },
            "release" => Command::Release,
            "button" => match rest {
                "down" => Command::Button(true),
                "up" => Command::Button(false),
                _ => return Err(wrong()),
            },
            "button2" | "button3" => match rest {
                "down" => Command::ExtraButton((name == "button3") as usize, true),
                "up" => Command::ExtraButton((name == "button3") as usize, false),
                _ => return Err(wrong()),
            },
            "click" => Command::Clicks(1),
            "double-click" => Command::Clicks(2),
            "long-press" => Command::LongPress,
            "tap" => Command::Tap(number()? as u8),
            "accel" => Command::Accel(three()?),
            "gyro" => Command::Gyro(three()?),
            // Not a float, which would lose digits of a long code.
            "pair" => Command::Pair(rest.parse().map_err(|_| wrong())?),
            "accept" => Command::FinishPairing(true),
            "reject" => Command::FinishPairing(false),
            "screen" if !rest.is_empty() => Command::Screen(rest.into()),
            "screenshot" if !rest.is_empty() => Command::Screenshot(rest.into()),
            "console" if !rest.is_empty() => Command::Console(rest.into()),
            "status" => Command::Status,
            "wait" => Command::Wait(number()? as u32),
            "quit" => Command::Quit,
            _ => return Err(wrong()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_parsed() {
        let parse = |line| Command::parse(line).unwrap();
        assert_eq!(parse(" speed 28.5 "), Some(Command::Speed(28.5)));
        assert_eq!(parse("stick -1 0.5"), Some(Command::Stick(-1.0, 0.5)));
        assert_eq!(parse("touch 465 -3"), Some(Command::Touch(465, 0)));
        assert_eq!(parse("charging on"), Some(Command::Charge(Charge::Charging)));
        assert_eq!(parse("pair 2147483647"), Some(Command::Pair(i32::MAX)));
        assert_eq!(parse("screenshot C:/a b/c.png"), Some(Command::Screenshot("C:/a b/c.png".into())));
        assert_eq!(parse("accel 0 0 1"), Some(Command::Accel([0.0, 0.0, 1.0])));
        assert_eq!(parse("board-lights none"), Some(Command::BoardLights(Some(0))));
        assert_eq!(parse("board-lock alarm"), Some(Command::BoardLock(Some(3))));
        assert_eq!(parse("bms 50 3.9 0.04"), Some(Command::Bms(50, 3.9, 0.04)));
        assert_eq!(parse("bms off"), Some(Command::Bms(0, 0.0, 0.0)));
        assert_eq!(parse("# comment"), None);
        assert_eq!(parse(""), None);
    }
    #[test]
    fn wrong_commands_are_rejected() {
        let wrong = "speed,speed fast,speed 1 2,speed NaN,stick 1,button,charging,fly,screenshot,bms 20,bms 51 4 0";
        for line in wrong.split(',') {
            assert!(Command::parse(line).is_err(), "{line}");
        }
    }
}
