//! The console port: USB Serial/JTAG, or UART0 on the board without native USB.
//!
//! Tasks on core 0 use the async functions; the drivers of `esp-hal` start on their
//! first use. [`write_polling`] works at any time.
//!
//! USB has an interrupt handler of its own here. Input must leave the hardware at once: a request of the host to the
//! device itself, such as for its name, overwrites the first 10 bytes of a packet that waits there. Some programs on a
//! PC ask all the time, and a task was too slow for one packet in a thousand.
use super::{sync::Critical, time};
use crate::{
    ConsolePort,
    host_wait::{HostWait, Next},
};
use core::{
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    task::{Context, Poll},
};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex,
    mutex::{Mutex, MutexGuard},
    pipe::Pipe,
    signal::Signal,
};
use embassy_time::{Duration, Timer, with_timeout};
use esp_hal::{
    Async, Blocking,
    interrupt::{InterruptHandler, Priority},
    peripherals::{GPIO19, GPIO20, GPIO43, GPIO44, LPWR, UART0, USB_DEVICE},
    uart::{self, Uart, UartRx, UartTx},
    usb::usb_serial_jtag::{self, UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx},
};

/// For [`write_polling`]: a host that takes nothing for this long is not reading. Tasks wait as in [`HostWait`].
const TX_TIMEOUT_MS: u32 = 50;
/// Hosts send a start-of-frame packet every millisecond.
const NO_SOF_MS: u32 = 4;
/// While waiting for the host: how often to check whether it is still there. Longer than [`NO_SOF_MS`].
const LOOK_AGAIN_MS: u64 = 5;
const UART_FIFO: u16 = 126;
/// Input that nobody has read yet. When it is full, the hardware makes a USB host wait. Enough for a long
/// `save_settings`, which arrives faster than its echo leaves.
const INPUT_BUFFER: usize = 1024;
const USB_PACKET: usize = 64;

type Shared<T> = Mutex<CriticalSectionRawMutex, T>;

enum Tx {
    Usb(UsbSerialJtagTx<'static, Blocking>),
    Uart(UartTx<'static, Async>),
}
enum Rx {
    /// Only kept. The interrupt reads.
    Usb(#[allow(dead_code)] UsbSerialJtagRx<'static, Blocking>),
    Uart(UartRx<'static, Async>),
}
// SAFETY: `esp-hal` binds the interrupt to the core that made these, so they must
// stay on it. All executors that use the console run on core 0.
unsafe impl Send for Tx {}
unsafe impl Send for Rx {}
/// A future of the drivers above, for tasks that can be spawned from outside.
struct OnCore0<F>(F);
// SAFETY: as above.
unsafe impl<F> Send for OnCore0<F> {}
impl<F: Future> Future for OnCore0<F> {
    type Output = F::Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context) -> Poll<F::Output> {
        // SAFETY: the field is pinned with the struct and never moved out.
        unsafe { self.map_unchecked_mut(|this| &mut this.0) }.poll(cx)
    }
}
struct Writer {
    tx: Option<Tx>,
    wait: HostWait,
}

static IS_UART: AtomicBool = AtomicBool::new(false);
static WRITER: Shared<Writer> = Mutex::new(Writer { tx: None, wait: HostWait::new() });
static READER: Shared<Option<Rx>> = Mutex::new(None);
static INPUT: Pipe<CriticalSectionRawMutex, INPUT_BUFFER> = Pipe::new();
/// A USB packet waits in the hardware until there is room in [`INPUT`].
static USB_INPUT_WAITS: AtomicBool = AtomicBool::new(false);
/// The USB port may have room for output again.
static USB_SENT: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Guards the register that enables the USB interrupts.
static USB_ENABLE: Critical<()> = Critical::new(());
/// When the start-of-frame flag was last cleared, and whether a host was there.
static SOF_CLEARED_MS: AtomicU32 = AtomicU32::new(0);
static SOF_SEEN: AtomicBool = AtomicBool::new(true);

/// Call once at boot, before the first output.
pub fn set_port(port: ConsolePort) {
    IS_UART.store(port == ConsolePort::Uart0, Relaxed);
}
pub fn port() -> ConsolePort {
    if IS_UART.load(Relaxed) { ConsolePort::Uart0 } else { ConsolePort::UsbSerialJtag }
}
fn now_ms() -> u32 {
    time::now_ms() as u32
}

/// Whether the host sent a frame lately. Between two calls the hardware keeps the
/// flag, so the answer can be as old as the last call.
fn sof_seen() -> bool {
    let usb = USB_DEVICE::regs();
    if usb.int_raw().read().sof().bit_is_set() {
        usb.int_clr().write(|w| w.sof().clear_bit_by_one());
        SOF_CLEARED_MS.store(now_ms(), Relaxed);
        SOF_SEEN.store(true, Relaxed);
    } else if now_ms().wrapping_sub(SOF_CLEARED_MS.load(Relaxed)) > NO_SOF_MS {
        SOF_SEEN.store(false, Relaxed);
    }
    SOF_SEEN.load(Relaxed)
}
/// True while a USB host sends frames, so not on a charger or power bank. Always
/// false for a UART. Takes a few milliseconds to be sure.
pub async fn usb_connected() -> bool {
    if port() != ConsolePort::UsbSerialJtag || !sof_seen() {
        return false;
    }
    Timer::after_millis(NO_SOF_MS as u64 + 1).await;
    sof_seen()
}

/// Starts the driver and shares out its halves.
async fn start(tx: &mut Option<Tx>) -> &mut Tx {
    if tx.is_none() {
        let (own, rx) = if IS_UART.load(Relaxed) {
            // SAFETY: only this module uses the console port and its pins, and this
            // runs once, under the lock of the writer.
            let (uart, rx, tx) = unsafe { (UART0::steal(), GPIO44::steal(), GPIO43::steal()) };
            // 115200 baud, 8N1.
            let uart = Uart::new(uart, uart::Config::default()).unwrap().with_rx(rx).with_tx(tx).into_async();
            let (rx, tx) = uart.split();
            (Tx::Uart(tx), Rx::Uart(rx))
        } else {
            // SAFETY: as above.
            let (usb, dp, dm) = unsafe { (USB_DEVICE::steal(), GPIO20::steal(), GPIO19::steal()) };
            // The internal PHY, as ESP-IDF selects it. The choice survives a reset, and `new` fails with the other one.
            LPWR::regs().usb_conf().modify(|_, w| w.sw_hw_usb_phy_sel().set_bit().sw_usb_phy_sel().clear_bit());
            let mut usb = UsbSerialJtag::new(usb, dp, dm, usb_serial_jtag::Config::default()).unwrap();
            usb.set_interrupt_handler(InterruptHandler::new(usb_interrupt, Priority::Priority1));
            let (rx, tx) = usb.split();
            (Tx::Usb(tx), Rx::Usb(rx))
        };
        *READER.lock().await = Some(rx);
        *tx = Some(own);
    }
    tx.as_mut().unwrap()
}

#[esp_hal::ram]
extern "C" fn usb_interrupt() {
    let raised = USB_DEVICE::regs().int_st().read();
    if raised.serial_in_empty().bit_is_set() {
        USB_ENABLE.with(|_| USB_DEVICE::regs().int_ena().modify(|_, w| w.serial_in_empty().clear_bit()));
        USB_SENT.signal(());
    }
    if raised.serial_out_recv_pkt().bit_is_set() {
        USB_ENABLE.with(|_| take_usb_packet());
    }
}
/// Moves the packet in the hardware to [`INPUT`], if there is room. Else the interrupt stays off and pending. Call it
/// with [`USB_ENABLE`].
#[esp_hal::ram]
fn take_usb_packet() {
    let usb = USB_DEVICE::regs();
    let room = INPUT.free_capacity() >= USB_PACKET;
    USB_INPUT_WAITS.store(!room, Relaxed);
    usb.int_ena().modify(|_, w| w.serial_out_recv_pkt().bit(room));
    if !room {
        return;
    }
    // Before reading, so that the next packet raises it again.
    usb.int_clr().write(|w| w.serial_out_recv_pkt().clear_bit_by_one());
    let mut bytes = [0; USB_PACKET];
    let mut count = 0;
    while count < USB_PACKET && usb.ep1_conf().read().serial_out_ep_data_avail().bit_is_set() {
        bytes[count] = usb.ep1().read().rdwr_byte().bits();
        count += 1;
    }
    let mut left = &bytes[..count];
    // The buffer is a ring, and one write stops at its end.
    while let Ok(written @ 1..) = INPUT.try_write(left) {
        left = &left[written..];
        if left.is_empty() {
            break;
        }
    }
}
/// Until the USB port has room for output, or a little earlier.
async fn usb_sent() {
    let usb = USB_DEVICE::regs();
    // Sends what is left in the hardware.
    usb.ep1_conf().modify(|_, w| w.wr_done().set_bit());
    USB_SENT.reset();
    usb.int_clr().write(|w| w.serial_in_empty().clear_bit_by_one());
    USB_ENABLE.with(|_| usb.int_ena().modify(|_, w| w.serial_in_empty().set_bit()));
    if usb.ep1_conf().read().serial_in_ep_data_free().bit_is_clear() {
        USB_SENT.wait().await;
    }
}

/// Waits for one byte, `\r` read as `\n`. Losing a race in `select` loses no input. Needs [`receive`].
pub async fn read() -> u8 {
    let mut byte = [0];
    INPUT.read(&mut byte).await;
    if USB_INPUT_WAITS.load(Relaxed) {
        USB_ENABLE.with(|_| take_usb_packet());
    }
    if byte[0] == b'\r' { b'\n' } else { byte[0] }
}
/// Run this beside the reader. Buffers input that arrives while a command runs. Never ends.
pub async fn receive() {
    start(&mut WRITER.lock().await.tx).await;
    let mut reader = READER.lock().await;
    INPUT.clear(); // Of an earlier host.
    let Some(Rx::Uart(rx)) = reader.as_mut() else {
        // The first packet may be there already.
        USB_ENABLE.with(|_| take_usb_packet());
        return core::future::pending().await;
    };
    let mut bytes = [0; 64];
    loop {
        // An error is a lost or damaged byte. The next ones are fine.
        if let Ok(count) = OnCore0(rx.read_async(&mut bytes)).await {
            INPUT.write_all(&bytes[..count]).await;
        }
    }
}

/// The right to write. Nothing else writes while it lives.
pub struct Out(MutexGuard<'static, CriticalSectionRawMutex, Writer>);

pub async fn lock() -> Out {
    Out(WRITER.lock().await)
}
/// Writes the whole text without other output in between.
pub async fn write(text: &[u8]) {
    lock().await.write(text).await;
}
impl Out {
    /// Sends `\n` as `\r\n` and waits until the host has taken all of it. Without
    /// a host, or with one that does not read, the text is dropped.
    pub async fn write(&mut self, text: &[u8]) {
        for (index, line) in text.split(|b| *b == b'\n').enumerate() {
            if index > 0 {
                self.raw(b"\r\n").await;
            }
            self.raw(line).await;
        }
        self.flush().await;
    }
    /// Waits until the USB port takes data. False if it does not, and the text must be dropped.
    async fn room(&mut self) -> bool {
        let Writer { tx, wait } = &mut *self.0;
        let Tx::Usb(tx) = start(tx).await else { return true };
        loop {
            match wait.next(now_ms(), tx.write_ready(), sof_seen()) {
                Next::Write => return true,
                Next::Drop => return false,
                Next::Wait => {
                    let _ = with_timeout(Duration::from_millis(LOOK_AGAIN_MS), usb_sent()).await;
                }
            }
        }
    }
    async fn raw(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() && self.room().await {
            let sent = match start(&mut self.0.tx).await {
                Tx::Uart(tx) => OnCore0(tx.write_async(bytes)).await.unwrap_or(bytes.len()),
                Tx::Usb(tx) => tx.write(bytes).unwrap_or(bytes.len()), // There is room.
            };
            bytes = &bytes[sent..];
        }
    }
    async fn flush(&mut self) {
        if IS_UART.load(Relaxed) {
            return;
        }
        while self.room().await {
            // The first step ends the transfer with an empty packet, the second one finds it taken.
            let Tx::Usb(tx) = start(&mut self.0.tx).await else { return };
            if tx.try_flush() {
                return;
            }
        }
    }
}

/// For interrupts, early boot and panics: takes no lock and waits for the hardware.
#[esp_hal::ram]
pub fn write_polling(text: &[u8]) {
    for &byte in text {
        if byte == b'\n' {
            put_polling(b'\r');
        }
        put_polling(byte);
    }
    if !IS_UART.load(Relaxed) {
        USB_DEVICE::regs().ep1_conf().modify(|_, w| w.wr_done().set_bit());
    }
}
/// Waits until the UART has sent everything, 11 ms at most. A reset or deep sleep would cut off the rest. USB does not
/// need it: `write_polling` hands over each text.
#[esp_hal::ram]
pub(super) fn wait_until_sent() {
    if IS_UART.load(Relaxed) {
        let uart = UART0::regs();
        while uart.status().read().txfifo_cnt().bits() > 0 || uart.fsm_status().read().st_utx_out().bits() > 0 {}
    }
}
#[esp_hal::ram]
fn put_polling(byte: u8) {
    static LAST_OK_MS: AtomicU32 = AtomicU32::new(0);
    if IS_UART.load(Relaxed) {
        let uart = UART0::regs();
        while uart.status().read().txfifo_cnt().bits() >= UART_FIFO {}
        // SAFETY: any byte is a valid FIFO entry.
        uart.fifo().write(|w| unsafe { w.rxfifo_rd_byte().bits(byte) });
        return;
    }
    let usb = USB_DEVICE::regs();
    let full = || usb.ep1_conf().read().serial_in_ep_data_free().bit_is_clear();
    if full() {
        usb.ep1_conf().modify(|_, w| w.wr_done().set_bit());
        while full() {
            if now_ms().wrapping_sub(LAST_OK_MS.load(Relaxed)) > TX_TIMEOUT_MS {
                return;
            }
        }
    }
    // SAFETY: any byte is a valid FIFO entry.
    usb.ep1().write(|w| unsafe { w.rdwr_byte().bits(byte) });
    LAST_OK_MS.store(now_ms(), Relaxed);
}
