//! The Bluetooth controller as the transport of the `trouble-host` stack.
//!
//! [`Controller`] passes the HCI packets through a [`Filter`]. It makes the stack
//! behave on the air like the NimBLE host of firmware up to 0.12, which the boards are
//! known to work with, keeps packets away that the stack cannot handle, and reports events that the stack hides.
use crate::{
    EspResult,
    backend::ble_port::{self, Port},
    sync::Critical,
};
use bt_hci_transport::{PacketKind, PacketToController, PacketToHost, ReadHciError, Transport};
use core::convert::Infallible;
use embassy_futures::{
    select::{Either, select},
    yield_now,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embedded_io::{Error, ErrorKind, ErrorType, Read, Write};

/// Longest packet: a header of 4 bytes and 255 bytes of data.
const MAX_PACKET: usize = 259;
/// Largest ATT packet that we announce.
pub const ATT_MTU: u16 = 256;
const CID_ATT: u16 = 4;
const CID_SIGNAL: u16 = 5;

/// What the stack does not report. HCI status codes, 0 is success.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The stack has set up the controller.
    Started,
    /// A connect call ended without a connection.
    ConnectFailed(u8),
    /// The first round trips on a new link are done.
    RemoteFeatures(u8),
    RemoteVersion(u8),
    /// Interval in 1.25 ms, timeout in 10 ms.
    ConnUpdated {
        status: u8,
        interval: u16,
        latency: u16,
        timeout: u16,
    },
    /// A write without response went to the controller.
    WriteSent,
    /// The board answered with impossible handles. The stack still waits for an answer.
    BadAnswer,
}

/// What to do with a packet from the stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outgoing {
    Send,
    /// Send it, and report `Event::WriteSent`.
    SendWrite,
    /// Do not send it. Tell the stack that it was sent and refused.
    RefuseMtu,
    /// Send it with this identifier in the byte after the opcode.
    SetId(u8),
}

/// What to do with data from the peer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Incoming {
    Pass,
    Drop,
    /// Drop it, and report `Event::BadAnswer`.
    Bad,
}

/// Checks the handles in the answers to discovery requests, byte by byte, because an
/// answer can come in several packets. The stack calculates with these handles without
/// a check, and asks for ever when a list is empty.
#[derive(Clone, Copy, Default)]
struct HandleCheck {
    /// Opcode of the request, 0 for no check.
    request: u8,
    /// Range for the next item.
    start: u32,
    end: u32,
    /// 0 until it is known.
    item_len: usize,
    item: [u8; 5],
    position: usize,
    /// Bytes still to come.
    left: usize,
    any: bool,
}
impl HandleCheck {
    /// `len`: of the answer without its opcode.
    fn begin(&mut self, len: usize) {
        (self.position, self.left, self.any) = (0, len, false);
        self.item_len = if self.request == 0x06 { 4 } else { 0 };
    }
    /// Returns false for an answer that the stack must not see.
    fn accepts(&mut self, bytes: &[u8]) -> bool {
        if self.request == 0 {
            return true;
        }
        self.left = self.left.saturating_sub(bytes.len());
        bytes.iter().all(|byte| self.accepts_byte(*byte)) && (self.left > 0 || self.any)
    }
    fn accepts_byte(&mut self, byte: u8) -> bool {
        if self.item_len == 0 {
            self.item_len = match (self.request, byte) {
                (0x04, 1) => 4,
                (0x04, 2) => 18,
                (0x08, 7 | 21) => byte as usize,
                _ => return false,
            };
            return true;
        }
        if let Some(place) = self.item.get_mut(self.position) {
            *place = byte;
        }
        self.position += 1;
        if self.position < self.item_len {
            return true;
        }
        self.position = 0;
        self.any = true;
        let [h0, h1, a, b, c] = self.item;
        let handle = u16::from_le_bytes([h0, h1]) as u32;
        // The last handle that belongs to this item.
        let last = match self.request {
            0x06 => u16::from_le_bytes([a, b]) as u32, // end of the service
            0x08 => u16::from_le_bytes([b, c]) as u32, // value of the characteristic
            _ => handle,
        };
        let right = match self.request {
            0x06 => last >= handle && last <= 0xffff,
            0x08 => last > handle && last < 0xffff,
            _ => handle < 0xffff,
        };
        let ok = right && (self.start..=self.end).contains(&handle);
        self.start = if self.request == 0x06 { last } else { handle } + 1;
        ok
    }
}

/// Decides about each packet. Pure, for the tests.
#[derive(Default)]
pub struct Filter {
    /// The stack waits for the answer to an ATT request.
    request_pending: bool,
    /// The rest of a dropped packet is still coming.
    dropping: bool,
    /// The rest of a discovery answer is still coming.
    checking: bool,
    check: HandleCheck,
    /// Identifier of the last request for other connection parameters.
    update_id: u8,
}
impl Filter {
    /// `head`: the first bytes of an ACL packet, up to the range of a discovery request.
    pub fn outgoing(&mut self, head: &[u8]) -> Outgoing {
        let &[_, flags, _, _, _, _, cid0, cid1, opcode, ref rest @ ..] = head else { return Outgoing::Send };
        let continued = flags >> 4 & 3 == 1;
        let cid = u16::from_le_bytes([cid0, cid1]);
        // The stack answers with an identifier of its own, which the board may ignore.
        if cid == CID_SIGNAL && opcode == 0x13 && !continued {
            return Outgoing::SetId(self.update_id);
        }
        if continued || cid != CID_ATT {
            return Outgoing::Send;
        }
        match opcode {
            // The stack always asks for a larger MTU. Here only the peer may ask, as it always was.
            0x02 => Outgoing::RefuseMtu,
            0x52 => Outgoing::SendWrite,
            // Even numbers are ours. Not a request: commands (0x40) and confirmations.
            _ => {
                if opcode & 0x41 == 0 && opcode != 0x1e {
                    self.request_pending = true;
                    self.check = match (opcode, rest) {
                        (0x04 | 0x06 | 0x08, &[s0, s1, e0, e1, ..]) => HandleCheck {
                            request: opcode,
                            start: u16::from_le_bytes([s0, s1]) as u32,
                            end: u16::from_le_bytes([e0, e1]) as u32,
                            ..HandleCheck::default()
                        },
                        _ => HandleCheck::default(),
                    };
                }
                Outgoing::Send
            }
        }
    }
    /// For an ACL packet. A peer could stop the stack with an empty packet, with answers
    /// that nobody asked for, and with impossible handles.
    pub fn incoming_data(&mut self, packet: &[u8]) -> Incoming {
        let [_, flags, _, _, data @ ..] = packet else { return Incoming::Drop };
        let mut checked = data;
        if flags >> 4 & 3 == 1 {
            if self.dropping {
                return Incoming::Drop;
            }
        } else {
            self.checking = false;
            self.dropping = !self.is_good(data);
            if self.dropping {
                return Incoming::Drop;
            }
            // After the header of 4 bytes comes the opcode, `is_good` has seen both.
            if data[2..4] == CID_ATT.to_le_bytes() && self.check.request != 0 && data[4] == self.check.request + 1 {
                self.checking = true;
                self.check.begin(u16::from_le_bytes([data[0], data[1]]) as usize - 1);
                checked = &data[5..];
            }
        }
        if self.checking && !self.check.accepts(checked) {
            self.dropping = true;
            return Incoming::Bad;
        }
        self.checking &= self.check.left > 0;
        Incoming::Pass
    }
    fn is_good(&mut self, data: &[u8]) -> bool {
        let &[len0, len1, cid0, cid1, ref payload @ ..] = data else { return false };
        let len = u16::from_le_bytes([len0, len1]);
        if payload.is_empty() || len > ATT_MTU || payload.len() > len as usize {
            return false;
        }
        let cid = u16::from_le_bytes([cid0, cid1]);
        if let (CID_SIGNAL, &[0x12, id, ..]) = (cid, payload) {
            self.update_id = id;
        }
        if cid != CID_ATT {
            return true;
        }
        // The stack reads the parameters of most packets without a look at the length.
        match payload[0] {
            0x1b | 0x1d => len >= 3,
            0x01 if len != 5 => false, // the error answer
            // Other odd numbers are answers.
            opcode if opcode & 1 != 0 => core::mem::take(&mut self.request_pending),
            0x02 | 0x0a => len == 3,
            0x04 | 0x0c => len == 5,
            0x06 => len >= 7,
            0x08 => len == 7 || len == 21,
            // With a UUID of 16 bytes the stack reads one byte too many.
            0x10 => len == 7,
            0x0e | 0x16 => len >= 5,
            0x12 | 0x52 => len >= 3,
            0x18 => len == 2,
            _ => false,
        }
    }
    /// `packet`: event code, length and data. Returns what to report, and false if the
    /// stack must not see it.
    pub fn incoming_event(&mut self, packet: &[u8]) -> (Option<Event>, bool) {
        match packet {
            // Disconnected.
            [0x05, ..] => {
                *self = Filter::default();
                (None, true)
            }
            // The address was read, the last command of the setup.
            [0x0e, _, _, 0x09, 0x10, 0, ..] => (Some(Event::Started), true),
            [0x0c, _, status, ..] => (Some(Event::RemoteVersion(*status)), false),
            // Connected, in the short and the long form.
            [0x3e, _, 0x01 | 0x0a, status @ 1..=255, ..] => (Some(Event::ConnectFailed(*status)), true),
            &[0x3e, _, 0x03, status, _, _, i0, i1, l0, l1, t0, t1, ..] => {
                let value = |low, high| u16::from_le_bytes([low, high]);
                let [interval, latency, timeout] = [value(i0, i1), value(l0, l1), value(t0, t1)];
                (Some(Event::ConnUpdated { status, interval, latency, timeout }), true)
            }
            [0x3e, _, 0x04, status, ..] => (Some(Event::RemoteFeatures(*status)), false),
            _ => (None, true),
        }
    }
}

/// The controller answers the two replies to a request for other connection parameters with the handle of the
/// connection. The stack does not expect any data there and would panic, so it gets the answer without the handle.
fn without_handle(event: &[u8]) -> Option<[u8; 6]> {
    match *event {
        [0x0e, _, packets, op @ (0x20 | 0x21), 0x20, status, _, ..] => Some([0x0e, 4, packets, op, 0x20, status]),
        _ => None,
    }
}

/// A packet as bytes, without its kind.
struct Raw<'a> {
    kind: PacketKind,
    data: &'a [u8],
}
impl<'a> PacketToHost<'a> for Raw<'a> {
    fn read_hci<R: Read>(kind: PacketKind, reader: &mut R, buf: &'a mut [u8]) -> Result<Self, ReadHciError<R::Error>> {
        let header = if kind == PacketKind::Event { 2 } else { 4 };
        reader.read_exact(buf.get_mut(..header).ok_or(ReadHciError::BufferTooSmall)?)?;
        let len =
            if kind == PacketKind::Event { buf[1] as usize } else { u16::from_le_bytes([buf[2], buf[3]]) as usize };
        let packet = buf.get_mut(..header + len).ok_or(ReadHciError::BufferTooSmall)?;
        reader.read_exact(&mut packet[header..])?;
        Ok(Raw { kind, data: packet })
    }
    async fn read_hci_async<R: embedded_io_async::Read>(
        _: PacketKind,
        _: &mut R,
        _: &'a mut [u8],
    ) -> Result<Self, ReadHciError<R::Error>> {
        // Our ports read whole packets with `read_hci`.
        Err(ReadHciError::InvalidValue)
    }
}

/// An ACL packet as bytes.
struct Data<'a>(&'a [u8]);
impl PacketToController for Data<'_> {
    const KIND: PacketKind = PacketKind::AclData;
    fn size(&self) -> usize {
        self.0.len()
    }
    fn write_hci<W: Write>(&self, mut writer: W) -> Result<(), W::Error> {
        writer.write_all(self.0)
    }
    async fn write_hci_async<W: embedded_io_async::Write>(&self, mut writer: W) -> Result<(), W::Error> {
        writer.write_all(self.0).await
    }
}

/// Keeps the first bytes of a packet. An answer about connection parameters has 14.
struct Head {
    bytes: [u8; 14],
    len: usize,
}
impl ErrorType for Head {
    type Error = Infallible;
}
impl Write for Head {
    fn write(&mut self, data: &[u8]) -> Result<usize, Infallible> {
        let count = data.len().min(self.bytes.len() - self.len);
        self.bytes[self.len..][..count].copy_from_slice(&data[..count]);
        self.len += count;
        Ok(data.len())
    }
    fn flush(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
}

/// The transport failed. The stack stops then.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TransportError;
impl core::fmt::Display for TransportError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Bluetooth transport error")
    }
}
impl core::error::Error for TransportError {}
impl Error for TransportError {
    fn kind(&self) -> ErrorKind {
        ErrorKind::Other
    }
}
impl<E: Error> From<ReadHciError<E>> for TransportError {
    fn from(_: ReadHciError<E>) -> Self {
        TransportError
    }
}

/// An own packet for the stack, for a connection handle.
#[derive(Clone, Copy)]
enum Reply {
    /// "One packet sent", so that the stack counts its buffers correctly.
    Completed([u8; 2]),
    MtuRefused([u8; 2]),
}

/// The running controller. Dropping it stops the controller, which can take long.
pub struct Controller {
    port: Port,
    filter: Critical<Filter>,
    replies: Channel<CriticalSectionRawMutex, Reply, 2>,
    /// The last packet was data: let the stack use it before the next one comes, so
    /// that a burst never fills its small queues.
    data_read: Critical<bool>,
    observer: fn(Event),
}
/// Starts the controller. `observer` runs on the task of the stack. Needs large blocks
/// of internal memory and blocks for a long time, so call it on `Worker`.
pub fn open(observer: fn(Event)) -> EspResult<Controller> {
    Ok(Controller {
        port: ble_port::open()?,
        filter: Critical::new(Filter::default()),
        replies: Channel::new(),
        data_read: Critical::new(false),
        observer,
    })
}
impl Controller {
    /// Returns false for a packet that the stack must not see.
    fn accepts(&self, packet: &Raw) -> bool {
        match packet.kind {
            PacketKind::Event => {
                let (event, pass) = self.filter.with(|f| f.incoming_event(packet.data));
                if let Some(event) = event {
                    (self.observer)(event);
                }
                pass
            }
            PacketKind::AclData => {
                self.data_read.set(true);
                let verdict = self.filter.with(|f| f.incoming_data(packet.data));
                if verdict == Incoming::Bad {
                    (self.observer)(Event::BadAnswer);
                }
                verdict == Incoming::Pass
            }
            _ => false,
        }
    }
}
impl ErrorType for &Controller {
    type Error = TransportError;
}
impl Transport for &Controller {
    async fn read<'a, P: PacketToHost<'a>>(&self, rx: &'a mut [u8]) -> Result<P, TransportError> {
        if self.data_read.with(core::mem::take) {
            yield_now().await;
        }
        let mut buf = [0; MAX_PACKET];
        loop {
            // An error is a malformed packet, which the port has dropped.
            let packet = match select(self.replies.receive(), self.port.read::<Raw>(&mut buf)).await {
                Either::First(Reply::Completed([low, high])) => {
                    return Ok(P::read_hci(PacketKind::Event, &mut &[0x13, 5, 1, low, high, 1, 0][..], rx)?);
                }
                Either::First(Reply::MtuRefused([low, high])) => {
                    // ATT error: request 0x02, handle 0, not supported.
                    let packet = [low, high & 0x0f | 0x20, 9, 0, 5, 0, 4, 0, 0x01, 0x02, 0, 0, 0x06];
                    return Ok(P::read_hci(PacketKind::AclData, &mut &packet[..], rx)?);
                }
                Either::Second(Ok(packet)) => packet,
                Either::Second(Err(_)) => continue,
            };
            if self.accepts(&packet) {
                if let (PacketKind::Event, Some(event)) = (packet.kind, without_handle(packet.data)) {
                    return Ok(P::read_hci(PacketKind::Event, &mut &event[..], rx)?);
                }
                return Ok(P::read_hci(packet.kind, &mut &*packet.data, rx)?);
            }
        }
    }
    async fn write<P: PacketToController>(&self, tx: &P) -> Result<(), TransportError> {
        let mut verdict = Outgoing::Send;
        if P::KIND == PacketKind::AclData {
            let mut head = Head { bytes: [0; 14], len: 0 };
            let _ = tx.write_hci(&mut head);
            verdict = self.filter.with(|f| f.outgoing(&head.bytes[..head.len]));
            if let Outgoing::SetId(id) = verdict {
                head.bytes[9] = id;
                return self.port.write(&Data(&head.bytes[..head.len])).await.map_err(|_| TransportError);
            }
            if verdict == Outgoing::RefuseMtu {
                let handle = [head.bytes[0], head.bytes[1] & 0x0f];
                self.replies.send(Reply::Completed(handle)).await;
                self.replies.send(Reply::MtuRefused(handle)).await;
                return Ok(());
            }
        }
        self.port.write(tx).await.map_err(|_| TransportError)?;
        if verdict == Outgoing::SendWrite {
            (self.observer)(Event::WriteSent);
        }
        Ok(())
    }
}
