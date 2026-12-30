//! The panel bus on SPI2 with DMA channel 0.
//!
//! Pixels travel in [`Chunk`]s. They are in internal RAM, which is fast enough for the ESP32-S3, or in PSRAM.
//! The end of a transfer is an interrupt; its handler is in RAM and touches no flash, so transfers
//! also end while another task writes to flash.
use super::sync::Semaphore;
use crate::{
    EspErr, EspResult, Mode as PinMode, Pool,
    lcd_types::{Bus, OPCODE_COLOR, OPCODE_READ, OPCODE_WRITE, Wires},
};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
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
        Chunk::in_pool(bytes, Pool::InternalDma)
    }
    /// The same in PSRAM. The driver writes the cache back before each transfer.
    pub fn in_psram(bytes: usize) -> Option<Chunk> {
        Chunk::in_pool(bytes, Pool::Psram)
    }
    fn in_pool(bytes: usize, pool: Pool) -> Option<Chunk> {
        let buffer = dma_slice::<u8>(bytes, pool)?;
        // A descriptor covers up to 4095 bytes, but only whole cache lines of PSRAM.
        let most = if pool == Pool::Psram { 4096 - 64 } else { 4095 };
        let descriptors = dma_slice::<DmaDescriptor>(bytes.div_ceil(most), Pool::InternalDma)?;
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
/// Zeroed DMA memory that is never freed.
fn dma_slice<T>(count: usize, pool: Pool) -> Option<DmaAlignedMut<'static, [T]>> {
    let buffer = Box::leak(Box::new(super::heap::Buffer::new(count * size_of::<T>(), pool)?));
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
/// The bus, owned by the panel driver.
pub struct Lcd {
    port: Port,
    bus: Bus,
    /// Sent, but not yet collected by [`Lcd::take_done`].
    done: Option<Chunk>,
}
// SAFETY: `esp-hal` marks the driver as not `Send`, because its interrupt stays on the core that created
// it. That is fine here: the interrupt only gives `DONE`, on whichever core.
unsafe impl Send for Lcd {}
static IN_USE: AtomicBool = AtomicBool::new(false);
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
fn start(bus: &Bus) -> EspResult<SpiDma<'static, Blocking>> {
    // SAFETY: only this module uses SPI2, DMA channel 0 and the panel pins, and there is one `Lcd`.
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
    let params = || {
        let pool = Pool::InternalDma;
        Some((dma_slice::<DmaDescriptor>(1, pool)?, dma_slice::<u8>(PARAM_BYTES, pool)?))
    };
    let (tx, rx) = params().zip(params()).ok_or(EspErr::NO_MEM)?;
    let tx = DmaTxBuf::new(tx.0, tx.1).map_err(|_| EspErr::NO_MEM)?;
    let rx = DmaRxBuf::new(rx.0, rx.1).map_err(|_| EspErr::NO_MEM)?;
    let mut spi = spi.with_dma(channel).with_buffers(rx, tx);
    spi.set_interrupt_handler(InterruptHandler::new(transfer_done, Priority::Priority1));
    Ok(spi)
}
impl Lcd {
    /// Starts the bus. There can be only one.
    pub fn new(bus: &Bus) -> EspResult<Lcd> {
        if IN_USE.swap(true, SeqCst) {
            return Err(EspErr::INVALID_STATE);
        }
        let spi = start(bus).inspect_err(|_| IN_USE.store(false, SeqCst))?;
        Ok(Lcd { port: Port::Idle(spi), bus: *bus, done: None })
    }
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
    /// Sends a command with its parameters. Waits for a pixel transfer to end first.
    pub fn tx_param(&mut self, cmd: u8, params: &[u8]) -> EspResult {
        let mut spi = self.idle()?;
        let result = self.header(&mut spi, OPCODE_WRITE, cmd).and_then(|(command, address)| {
            if params.is_empty() && command == Command::None {
                return Ok(()); // The command byte is already out.
            }
            spi.half_duplex_write(DataMode::Single, command, address, 0, params).map_err(|_| EspErr::FAIL)
        });
        self.release();
        self.port = Port::Idle(spi);
        result
    }
    /// Sends a command and reads its answer.
    pub fn rx_param(&mut self, cmd: u8, out: &mut [u8]) -> EspResult {
        let mut spi = self.idle()?;
        let slow = spi.apply_config(&config(READ_HZ.min(self.bus.hz)));
        let result = slow.map_err(|_| EspErr::FAIL).and_then(|()| {
            let (command, address) = self.header(&mut spi, OPCODE_READ, cmd)?;
            spi.half_duplex_read(DataMode::Single, command, address, 0, out).map_err(|_| EspErr::FAIL)
        });
        let fast = spi.apply_config(&config(self.bus.hz)).map_err(|_| EspErr::FAIL);
        self.release();
        self.port = Port::Idle(spi);
        result.and(fast)
    }
    /// Starts to send `len` bytes of `chunk` and returns at once. [`Lcd::take_done`] gives the chunk back.
    /// Only one transfer may be in progress.
    pub fn tx_color(&mut self, cmd: u8, mut chunk: Chunk, len: usize) -> Result<(), (EspErr, Chunk)> {
        if len == 0 || len > chunk.len() {
            return Err((EspErr::INVALID_SIZE, chunk));
        }
        if self.done.is_some() || !matches!(self.port, Port::Idle(_)) {
            return Err((EspErr::INVALID_STATE, chunk));
        }
        let mut spi = match self.idle() {
            Ok(spi) => spi,
            Err(e) => return Err((e, chunk)),
        };
        let (command, address) = match self.header(&mut spi, OPCODE_COLOR, cmd) {
            Ok(header) => header,
            Err(e) => {
                self.release();
                self.port = Port::Idle(spi);
                return Err((e, chunk));
            }
        };
        let lines = if let Wires::Quad { .. } = self.bus.wires { DataMode::Quad } else { DataMode::Single };
        chunk.0.set_length(len);
        DONE.take(0);
        spi.clear_interrupts(SpiInterrupt::TransferDone);
        spi.listen(SpiInterrupt::TransferDone);
        match spi.half_duplex_write_buffer(lines, command, address, 0, len, chunk.0) {
            Ok(transfer) => {
                self.port = Port::Sending(transfer);
                Ok(())
            }
            Err((_, mut spi, buffer)) => {
                spi.unlisten(SpiInterrupt::TransferDone);
                self.release();
                self.port = Port::Idle(spi);
                Err((EspErr::FAIL, Chunk(buffer)))
            }
        }
    }
    /// Waits for the pixel transfer to end. After the timeout the transfer is given up: the second
    /// value is false, and the chunk comes back all the same. `None` if nothing was sent.
    pub fn take_done(&mut self, timeout_ms: u32) -> Option<(Chunk, bool)> {
        if let Some(chunk) = self.done.take() {
            return Some((chunk, true));
        }
        let Port::Sending(transfer) = &mut self.port else { return None };
        let done = DONE.take(timeout_ms);
        if !done {
            transfer.cancel();
        }
        if let Ok(spi) = self.idle() {
            self.port = Port::Idle(spi);
        }
        self.done.take().map(|chunk| (chunk, done))
    }
    /// True while the DMA may still read a chunk.
    pub fn is_busy(&self) -> bool {
        matches!(&self.port, Port::Sending(t) if !t.is_done())
    }
}
impl Drop for Lcd {
    /// A transfer in progress is cancelled.
    fn drop(&mut self) {
        self.port = Port::Off;
        IN_USE.store(false, SeqCst);
    }
}
