//! The panel bus on SPI2 with DMA channel 0.
//!
//! The DMA of `esp-hal` only reads internal RAM, so pixels travel in [`Chunk`]s from that pool.
//! The end of a transfer is an interrupt; its handler is in RAM and touches no flash, so transfers
//! also end while another task writes to flash.
use super::sync::{Mutex, Semaphore};
use crate::{
    EspErr, EspResult, Mode as PinMode, Pool,
    lcd_types::{Bus, OPCODE_COLOR, OPCODE_READ, OPCODE_WRITE, Wires},
};
use alloc::boxed::Box;
use esp_hal::{
    Blocking,
    dma::{DmaDescriptor, DmaRxBuf, DmaTxBuf, aligned::DmaAlignedMut},
    gpio::AnyPin,
    interrupt::{InterruptHandler, Priority},
    peripherals::{DMA_CH0, SPI2},
    spi::{
        Mode,
        master::{Address, Command, Config, DataMode, Spi, SpiDma, SpiDmaTransfer, SpiInterrupt},
    },
    time::Rate,
};

/// Most parameters of one command (GC9A01 gamma tables need 12).
const PARAM_BYTES: usize = 64;
/// ESP-IDF adds dummy bits to make a read work at 80 MHz through the GPIO matrix. `esp-hal` does
/// not, so the only read (the panel ID, for the log) uses a slower clock.
const READ_HZ: u32 = 10_000_000;

/// A pixel buffer that the DMA can read. The bus owns it during a transfer.
pub struct Chunk(DmaTxBuf);
impl Chunk {
    /// `None` when out of memory.
    pub fn new(bytes: usize) -> Option<Chunk> {
        let buffer = dma_slice::<u8>(bytes)?;
        let descriptors = dma_slice::<DmaDescriptor>(bytes.div_ceil(4095))?;
        DmaTxBuf::new(descriptors, buffer).ok().map(Chunk)
    }
}
impl core::ops::Deref for Chunk {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.0.as_slice()
    }
}
impl core::ops::DerefMut for Chunk {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.0.as_mut_slice()
    }
}
/// Zeroed DMA memory that is never freed, as the chunk buffers of the C++ firmware.
fn dma_slice<T>(count: usize) -> Option<DmaAlignedMut<'static, [T]>> {
    let buffer = Box::leak(Box::new(super::heap::Buffer::new(count * size_of::<T>(), Pool::InternalDma)?));
    // SAFETY: the buffer is leaked, zeroed, aligned to 64 bytes and large enough. `T` is only `u8` or
    // `DmaDescriptor` (three plain words), for which zero is a valid value.
    unsafe {
        Some(DmaAlignedMut::new_unchecked(core::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast::<T>(), count)))
    }
}

enum Port {
    Off,
    Idle(SpiDma<'static, Blocking>),
    Sending(SpiDmaTransfer<'static, Blocking, DmaTxBuf>),
}
struct State {
    port: Port,
    bus: Bus,
    /// Sent, but not yet collected by [`take_done`].
    done: Option<Chunk>,
}
// SAFETY: the driver is only used with `STATE` locked, so by one task at a time.
unsafe impl Send for State {}
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Given by the interrupt at the end of a pixel transfer.
static DONE: Semaphore = Semaphore::new();

#[esp_hal::ram]
extern "C" fn transfer_done() {
    let spi = SPI2::regs();
    if spi.dma_int_st().read().trans_done().bit_is_set() {
        // One interrupt per pixel transfer. Commands are polled.
        spi.dma_int_ena().modify(|_, w| w.trans_done().clear_bit());
        DONE.give_from_isr();
    }
}

fn config(hz: u32) -> Config {
    Config::default().with_frequency(Rate::from_hz(hz)).with_mode(Mode::_0)
}
/// Starts the bus.
pub fn init(bus: &Bus) -> EspResult {
    let mut state = STATE.lock();
    if state.is_some() {
        return Err(EspErr::INVALID_STATE);
    }
    // SAFETY: only this module uses SPI2, DMA channel 0 and the panel pins, and `STATE` was empty.
    let (spi, channel) = unsafe { (SPI2::steal(), DMA_CH0::steal()) };
    let pin = |n: i32| {
        // SAFETY: as above.
        super::gpio::is_valid(n).then(|| unsafe { AnyPin::steal(n as u8) }).ok_or(EspErr::INVALID_ARG)
    };
    let spi = Spi::new(spi, config(bus.hz)).map_err(|_| EspErr::INVALID_ARG)?.with_sck(pin(bus.clk)?);
    let spi = match bus.wires {
        Wires::Quad { data } => spi
            .with_sio0(pin(data[0])?)
            .with_sio1(pin(data[1])?)
            .with_sio2(pin(data[2])?)
            .with_sio3(pin(data[3])?)
            .with_cs(pin(bus.cs)?),
        Wires::Spi { mosi, dc } => {
            // The command and its data are two transfers, so CS is a plain output here.
            for n in [bus.cs, dc] {
                super::gpio::config(n, PinMode::Output, crate::Pull::None, crate::Edge::None)?;
            }
            super::gpio::set_level(bus.cs, true);
            spi.with_mosi(pin(mosi)?)
        }
    };
    let params = || Some((dma_slice::<DmaDescriptor>(1)?, dma_slice::<u8>(PARAM_BYTES)?));
    let (tx, rx) = params().zip(params()).ok_or(EspErr::NO_MEM)?;
    let tx = DmaTxBuf::new(tx.0, tx.1).map_err(|_| EspErr::NO_MEM)?;
    let rx = DmaRxBuf::new(rx.0, rx.1).map_err(|_| EspErr::NO_MEM)?;
    let mut spi = spi.with_dma(channel).with_buffers(rx, tx);
    spi.set_interrupt_handler(InterruptHandler::new(transfer_done, Priority::Priority1));
    *state = Some(State { port: Port::Idle(spi), bus: *bus, done: None });
    Ok(())
}
/// Stops the bus. A transfer in progress is cancelled and its buffer freed.
pub fn deinit() {
    *STATE.lock() = None;
}

impl State {
    /// Takes the driver out of the state. Waits for a pixel transfer to end first.
    fn idle(&mut self) -> Result<SpiDma<'static, Blocking>, EspErr> {
        match core::mem::replace(&mut self.port, Port::Off) {
            Port::Off => Err(EspErr::INVALID_STATE),
            Port::Idle(spi) => Ok(spi),
            Port::Sending(transfer) => {
                let (spi, buffer) = transfer.wait();
                self.release();
                self.done = Some(Chunk(buffer));
                Ok(spi)
            }
        }
    }
    /// Ends the transaction of a bus whose CS is a plain output.
    fn release(&self) {
        if let Wires::Spi { .. } = self.bus.wires {
            super::gpio::set_level(self.bus.cs, true);
        }
    }
    /// Selects the panel. With a DC line this sends the command byte; on QSPI the command is part
    /// of the data transfer that follows.
    fn header(&self, spi: &mut SpiDma<'static, Blocking>, opcode: u8, cmd: u8) -> EspResult<(Command, Address)> {
        match self.bus.wires {
            Wires::Quad { .. } => Ok((
                Command::_8Bit(opcode as u16, DataMode::Single),
                Address::_24Bit((cmd as u32) << 8, DataMode::Single),
            )),
            Wires::Spi { dc, .. } => {
                super::gpio::set_level(dc, false);
                super::gpio::set_level(self.bus.cs, false);
                spi.half_duplex_write(DataMode::Single, Command::None, Address::None, 0, &[cmd])
                    .map_err(|_| EspErr::FAIL)?;
                super::gpio::set_level(dc, true);
                Ok((Command::None, Address::None))
            }
        }
    }
}
/// Sends a command with its parameters. Waits for a pixel transfer to end first.
pub fn tx_param(cmd: u8, params: &[u8]) -> EspResult {
    let mut state = STATE.lock();
    let state = state.as_mut().ok_or(EspErr::INVALID_STATE)?;
    let mut spi = state.idle()?;
    let result = state.header(&mut spi, OPCODE_WRITE, cmd).and_then(|(command, address)| {
        if params.is_empty() && command == Command::None {
            return Ok(()); // The command byte is already out.
        }
        spi.half_duplex_write(DataMode::Single, command, address, 0, params).map_err(|_| EspErr::FAIL)
    });
    state.release();
    state.port = Port::Idle(spi);
    result
}
/// Sends a command and reads its answer.
pub fn rx_param(cmd: u8, out: &mut [u8]) -> EspResult {
    let mut state = STATE.lock();
    let state = state.as_mut().ok_or(EspErr::INVALID_STATE)?;
    let mut spi = state.idle()?;
    let slow = spi.apply_config(&config(READ_HZ.min(state.bus.hz)));
    let result = slow.map_err(|_| EspErr::FAIL).and_then(|()| {
        let (command, address) = state.header(&mut spi, OPCODE_READ, cmd)?;
        spi.half_duplex_read(DataMode::Single, command, address, 0, out).map_err(|_| EspErr::FAIL)
    });
    let fast = spi.apply_config(&config(state.bus.hz)).map_err(|_| EspErr::FAIL);
    state.release();
    state.port = Port::Idle(spi);
    result.and(fast)
}
/// Starts to send `len` bytes of `chunk` and returns at once. [`take_done`] gives the chunk back.
/// Only one transfer may be in progress.
pub fn tx_color(cmd: u8, mut chunk: Chunk, len: usize) -> Result<(), (EspErr, Chunk)> {
    let mut state = STATE.lock();
    let Some(state) = state.as_mut() else { return Err((EspErr::INVALID_STATE, chunk)) };
    if len == 0 || len > chunk.len() {
        return Err((EspErr::INVALID_SIZE, chunk));
    }
    if state.done.is_some() || !matches!(state.port, Port::Idle(_)) {
        return Err((EspErr::INVALID_STATE, chunk));
    }
    let mut spi = match state.idle() {
        Ok(spi) => spi,
        Err(e) => return Err((e, chunk)),
    };
    let (command, address) = match state.header(&mut spi, OPCODE_COLOR, cmd) {
        Ok(header) => header,
        Err(e) => {
            state.release();
            state.port = Port::Idle(spi);
            return Err((e, chunk));
        }
    };
    let lines = if let Wires::Quad { .. } = state.bus.wires { DataMode::Quad } else { DataMode::Single };
    chunk.0.set_length(len);
    DONE.take(0);
    spi.clear_interrupts(SpiInterrupt::TransferDone);
    spi.listen(SpiInterrupt::TransferDone);
    match spi.half_duplex_write_buffer(lines, command, address, 0, len, chunk.0) {
        Ok(transfer) => {
            state.port = Port::Sending(transfer);
            Ok(())
        }
        Err((_, mut spi, buffer)) => {
            spi.unlisten(SpiInterrupt::TransferDone);
            state.release();
            state.port = Port::Idle(spi);
            Err((EspErr::FAIL, Chunk(buffer)))
        }
    }
}
/// Waits for the pixel transfer to end. After the timeout the transfer is given up: the second
/// value is false, and the chunk comes back all the same. `None` if nothing was sent.
pub fn take_done(timeout_ms: u32) -> Option<(Chunk, bool)> {
    if let Some(state) = STATE.lock().as_mut() {
        if let Some(chunk) = state.done.take() {
            return Some((chunk, true));
        }
        if !matches!(state.port, Port::Sending(_)) {
            return None;
        }
    }
    // Not locked while waiting: a command from another task waits for the transfer itself.
    let done = DONE.take(timeout_ms);
    let mut state = STATE.lock();
    let state = state.as_mut()?;
    if let Port::Sending(transfer) = &mut state.port
        && !done
    {
        transfer.cancel();
    }
    if let Ok(spi) = state.idle() {
        state.port = Port::Idle(spi);
    }
    state.done.take().map(|chunk| (chunk, done))
}
/// True while the DMA may still read a chunk.
pub fn is_busy() -> bool {
    STATE.lock().as_ref().is_some_and(|s| matches!(&s.port, Port::Sending(t) if !t.is_done()))
}
