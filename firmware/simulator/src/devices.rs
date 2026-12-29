//! The chips on the I2C bus, as the drivers see them: register files that show the state of [`World`].
//! Nothing here depends on the hardware layer, so a chip can be tested with plain bytes.
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Charge {
    /// On battery.
    Unplugged,
    Charging,
    /// Plugged in, battery full.
    Full,
    /// Plugged in, but the charger reports a fault. Only the SY6970 has a register for it.
    Fault,
}
/// What a person can do to the remote, and what its sensors measure.
#[derive(Clone, Debug)]
pub struct World {
    pub battery_mv: u16,
    pub charge: Charge,
    pub charge_ma: u16,
    /// Fingers on the panel, in panel pixels.
    pub touches: Vec<(u16, u16)>,
    /// Acceleration in g, and rotation in degrees per second, on the axes of the chip.
    pub accel: [f32; 3],
    pub gyro: [f32; 3],
    /// 1 or 2 taps on the case that the remote has not read yet.
    pub taps: u8,
    /// Vibration effects that the remote started.
    pub vibrations: u32,
}
impl Default for World {
    fn default() -> Self {
        World {
            battery_mv: 4000,
            charge: Charge::Unplugged,
            charge_ma: 480,
            touches: Vec::new(),
            accel: [0.0, 0.0, 1.0],
            gyro: [0.0; 3],
            taps: 0,
            vibrations: 0,
        }
    }
}
pub type SharedWorld = Arc<Mutex<World>>;

/// The panel's controllers know at most this many fingers.
const MAX_TOUCHES: usize = 5;

type Registers = [u8; 256];
/// One chip. Each access is a register number, then either bytes to write or a read of the next registers.
pub struct Chip {
    registers: Registers,
    /// Brings the registers up to date before a read of the given register.
    read: fn(&mut Registers, &mut World, u8),
    /// Reacts to a value that was written.
    written: fn(&mut Registers, &mut World, u8, u8),
    /// Answers a read without a register number, for chips that get the number in a transfer before it.
    answer: fn(u8, &World, &mut [u8]),
    /// First byte of the last transfer that wrote something.
    last: u8,
    world: SharedWorld,
}
impl Chip {
    fn new(
        world: &SharedWorld,
        initial: &[(u8, u8)],
        read: fn(&mut Registers, &mut World, u8),
        written: fn(&mut Registers, &mut World, u8, u8),
    ) -> Self {
        let mut registers = [0; 256];
        for &(register, value) in initial {
            registers[register as usize] = value;
        }
        Chip { registers, read, written, answer: |_, _, data| data.fill(0), last: 0, world: world.clone() }
    }
    pub fn transfer(&mut self, write: &[u8], read: &mut [u8]) {
        let mut world = self.world.lock().unwrap();
        let Some((&first, values)) = write.split_first() else { return (self.answer)(self.last, &world, read) };
        self.last = first;
        for (offset, &value) in values.iter().enumerate() {
            let register = first.wrapping_add(offset as u8);
            self.registers[register as usize] = value;
            (self.written)(&mut self.registers, &mut world, register, value);
        }
        if !read.is_empty() {
            (self.read)(&mut self.registers, &mut world, first);
            for (offset, out) in read.iter_mut().enumerate() {
                *out = self.registers[first.wrapping_add(offset as u8) as usize];
            }
        }
    }
}
fn nothing_written(_: &mut Registers, _: &mut World, _: u8, _: u8) {}

/// The two bytes of a coordinate: the high nibble comes first.
fn coordinate(value: u16) -> [u8; 2] {
    [(value >> 8) as u8 & 0x0F, value as u8]
}
/// CST816S touch controller, one finger.
pub fn cst816s(world: &SharedWorld) -> Chip {
    fn read(registers: &mut Registers, world: &mut World, _: u8) {
        registers[0x02] = world.touches.len().min(1) as u8;
        if let Some(&(x, y)) = world.touches.first() {
            registers[0x03..0x05].copy_from_slice(&coordinate(x));
            registers[0x05..0x07].copy_from_slice(&coordinate(y));
        }
    }
    Chip::new(world, &[(0xA7, 0xB4)], read, nothing_written)
}
/// FT5x06 family (FT3168), up to five fingers with six bytes each.
pub fn ft5x06(world: &SharedWorld) -> Chip {
    fn read(registers: &mut Registers, world: &mut World, _: u8) {
        registers[0x02] = world.touches.len().min(MAX_TOUCHES) as u8;
        for (i, &(x, y)) in world.touches.iter().take(MAX_TOUCHES).enumerate() {
            let at = 0x03 + 6 * i;
            registers[at..at + 2].copy_from_slice(&coordinate(x));
            registers[at + 2..at + 4].copy_from_slice(&coordinate(y));
        }
    }
    Chip::new(world, &[], read, nothing_written)
}
/// CST9217, one finger. Its registers have two bytes, and register 0xD000 holds the finger.
pub fn cst9217(world: &SharedWorld) -> Chip {
    fn answer(last: u8, world: &World, data: &mut [u8]) {
        data.fill(0);
        if let (0xD0, Some(&(x, y))) = (last, world.touches.first()) {
            let low = (x << 4 | y & 0x0F) as u8;
            for (to, from) in data.iter_mut().zip([0x06, (x >> 4) as u8, (y >> 4) as u8, low, 0, 1, 0xAB]) {
                *to = from;
            }
        } else if data.len() > 6 {
            data[6] = 0xAB;
        }
    }
    Chip { answer, ..Chip::new(world, &[], |_, _, _| {}, nothing_written) }
}
/// SY6970 charger.
pub fn sy6970(world: &SharedWorld) -> Chip {
    fn read(registers: &mut Registers, world: &mut World, _: u8) {
        let plugged = world.charge != Charge::Unplugged;
        let state = match world.charge {
            Charge::Unplugged | Charge::Fault => 0,
            Charge::Charging => 2,
            Charge::Full => 3,
        };
        registers[0x0B] = state << 3 | (plugged as u8) << 2;
        registers[0x0C] = if world.charge == Charge::Fault { 0x20 } else { 0 }; // CHRG_FAULT: thermal shutdown
        registers[0x0E] = (world.battery_mv.saturating_sub(2304) / 20).min(0x7F) as u8;
        registers[0x12] = if world.charge == Charge::Charging { (world.charge_ma / 50).min(0x7F) as u8 } else { 0 };
    }
    Chip::new(world, &[(0x14, 0x00)], read, |registers, _, register, value| {
        // Bit 7 resets the chip and clears itself, and the part number cannot be written.
        if register == 0x14 {
            registers[0x14] = value & 0x78;
        }
    })
}
/// AXP2101 power chip.
pub fn axp2101(world: &SharedWorld) -> Chip {
    fn read(registers: &mut Registers, world: &mut World, _: u8) {
        let plugged = world.charge != Charge::Unplugged;
        registers[0x00] = 0x08 | (plugged as u8) << 5;
        registers[0x01] = match world.charge {
            Charge::Unplugged => 0x08 | 5,
            Charge::Charging => 2,
            Charge::Full => 4,
            Charge::Fault => 5,
        };
        registers[0x34] = (world.battery_mv >> 8) as u8 & 0x3F;
        registers[0x35] = world.battery_mv as u8;
    }
    Chip::new(world, &[(0x03, 0x4A)], read, nothing_written)
}
/// QMI8658 motion sensor, with the ranges that the firmware sets: 4 g and 512 degrees per second.
pub fn qmi8658(world: &SharedWorld) -> Chip {
    fn sample(value: f32, range: f32) -> [u8; 2] {
        ((value / range * 32768.0) as i16).to_le_bytes()
    }
    fn read(registers: &mut Registers, world: &mut World, first: u8) {
        for i in 0..3 {
            registers[0x35 + 2 * i..][..2].copy_from_slice(&sample(world.accel[i], 4.0));
            registers[0x3B + 2 * i..][..2].copy_from_slice(&sample(world.gyro[i], 512.0));
        }
        registers[0x2E] = 0x03; // both sensors have new data
        registers[0x2F] = (world.taps > 0) as u8 * 0x02;
        registers[0x59] = world.taps;
        // Reading the kind of tap takes the event.
        if first == 0x59 {
            world.taps = 0;
        }
    }
    fn written(registers: &mut Registers, _: &mut World, register: u8, value: u8) {
        match register {
            0x60 if value == 0xB0 => registers[0x4D] = 0x80,     // reset done
            0x0A => registers[0x2D] = (value != 0) as u8 * 0x80, // command done, until it is acknowledged
            _ => {}
        }
    }
    Chip::new(world, &[(0x00, 0x05)], read, written)
}
/// DRV2605 vibration driver. An effect ends at once.
pub fn drv2605(world: &SharedWorld) -> Chip {
    const REG_MODE: usize = 0x01;
    const REG_GO: u8 = 0x0C;
    fn written(registers: &mut Registers, world: &mut World, register: u8, value: u8) {
        if register == REG_GO && value & 1 != 0 {
            world.vibrations += (registers[REG_MODE] & 0x07 == 0) as u32; // not a calibration
            registers[REG_GO as usize] = 0;
        }
    }
    // Status: a DRV2605L without a fault
    Chip::new(world, &[(0x00, 0xE0)], |_, _, _| {}, written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(change: impl FnOnce(&mut World)) -> SharedWorld {
        let mut world = World::default();
        change(&mut world);
        Arc::new(Mutex::new(world))
    }
    fn read<const N: usize>(chip: &mut Chip, register: u8) -> [u8; N] {
        let mut out = [0; N];
        chip.transfer(&[register], &mut out);
        out
    }

    #[test]
    fn touch_controllers_report_fingers() {
        let world = world(|w| w.touches = vec![(300, 17), (5, 400)]);
        assert_eq!(read(&mut cst816s(&world), 0x02), [1, 0x01, 0x2C, 0x00, 0x11]);
        let mut ft = ft5x06(&world);
        assert_eq!(read(&mut ft, 0x02), [2]);
        assert_eq!(read(&mut ft, 0x03), [0x01, 0x2C, 0x00, 0x11, 0, 0, 0x00, 0x05, 0x01, 0x90, 0, 0]);
        let mut cst = cst9217(&world);
        let mut finger = || {
            let mut out = [0; 10];
            cst.transfer(&[0xD0, 0x00], &mut []);
            cst.transfer(&[], &mut out);
            out
        };
        assert_eq!(finger(), [0x06, 0x12, 0x01, 0xC1, 0, 1, 0xAB, 0, 0, 0]);
        world.lock().unwrap().touches.clear();
        assert_eq!(finger(), [0, 0, 0, 0, 0, 0, 0xAB, 0, 0, 0]);
        assert_eq!(read(&mut ft, 0x02), [0]);
        assert_eq!(read(&mut cst816s(&world), 0x02), [0]);
    }
    #[test]
    fn chargers_report_the_battery() {
        let world = world(|w| (w.battery_mv, w.charge, w.charge_ma) = (3904, Charge::Charging, 500));
        let (mut sy, mut axp) = (sy6970(&world), axp2101(&world));
        let ([status], [voltage], [current]) = (read(&mut sy, 0x0B), read(&mut sy, 0x0E), read(&mut sy, 0x12));
        assert_eq!((status, voltage as u16 * 20 + 2304, current as u16 * 50), (0x14, 3904, 500));
        assert_eq!(read(&mut axp, 0x34), 3904u16.to_be_bytes());
        assert_eq!(read(&mut axp, 0x00), [0x28, 0x02]);
        world.lock().unwrap().charge = Charge::Unplugged;
        assert_eq!(read(&mut sy, 0x0B), [0, 0]);
        assert_eq!(read(&mut axp, 0x00), [0x08, 0x0D]);
        world.lock().unwrap().charge = Charge::Fault;
        assert_eq!(read(&mut sy, 0x0B), [0x04, 0x20]);
    }
    #[test]
    fn written_registers_are_kept() {
        let mut chip = axp2101(&world(|_| {}));
        chip.transfer(&[0x62, 16, 3], &mut []);
        assert_eq!(read(&mut chip, 0x62), [16, 3]);
    }
    #[test]
    fn motion_sensor_measures_and_taps_once() {
        let world = world(|w| (w.accel, w.gyro, w.taps) = ([0.0, -1.0, 0.5], [256.0, 0.0, 0.0], 2));
        let mut chip = qmi8658(&world);
        let raw = read::<12>(&mut chip, 0x35);
        let values: Vec<_> = raw.chunks(2).map(|v| i16::from_le_bytes([v[0], v[1]])).collect();
        assert_eq!(values, [0, -8192, 4096, 16384, 0, 0]);
        assert_eq!((read(&mut chip, 0x2F), read(&mut chip, 0x59)), ([0x02], [2]));
        assert_eq!(read(&mut chip, 0x2F), [0]);
        chip.transfer(&[0x0A, 0x0C], &mut []);
        assert_eq!(read(&mut chip, 0x2D), [0x80]);
        chip.transfer(&[0x0A, 0x00], &mut []);
        assert_eq!(read(&mut chip, 0x2D), [0]);
    }
    #[test]
    fn vibration_effects_are_counted_but_calibration_is_not() {
        let world = world(|_| {});
        let mut chip = drv2605(&world);
        for mode in [7, 0] {
            chip.transfer(&[0x01, mode], &mut []);
            chip.transfer(&[0x0C, 1], &mut []);
            assert_eq!(read(&mut chip, 0x0C), [0]);
        }
        assert_eq!(world.lock().unwrap().vibrations, 1);
    }
}
