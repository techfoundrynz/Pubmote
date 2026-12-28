//! The Bluetooth controller as the transport of the `trouble-host` stack.
//!
//! [`Controller`] passes the HCI packets through a [`Filter`]. It makes the stack
//! behave on the air like the NimBLE host of the C firmware, keeps packets away that
//! the stack cannot handle, and reports events that the stack hides.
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
/// Largest ATT packet that we announce, as CONFIG_BT_NIMBLE_ATT_PREFERRED_MTU.
pub const ATT_MTU: u16 = 256;
const CID_ATT: u16 = 4;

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
}

/// What to do with a packet from the stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outgoing {
    Send,
    /// Send it, and report `Event::WriteSent`.
    SendWrite,
    /// Do not send it. Tell the stack that it was sent and refused.
    RefuseMtu,
}

/// Decides about each packet. Pure, for the tests.
#[derive(Default)]
pub struct Filter {
    /// The stack waits for the answer to an ATT request.
    request_pending: bool,
    /// The rest of a dropped packet is still coming.
    dropping: bool,
}
impl Filter {
    /// `head`: the first bytes of an ACL packet, up to the ATT opcode.
    pub fn outgoing(&mut self, head: &[u8]) -> Outgoing {
        let &[_, flags, _, _, _, _, cid0, cid1, opcode] = head else { return Outgoing::Send };
        let continued = flags >> 4 & 3 == 1;
        if continued || u16::from_le_bytes([cid0, cid1]) != CID_ATT {
            return Outgoing::Send;
        }
        match opcode {
            // The stack always asks for a larger MTU. NimBLE never did, only the peer.
            0x02 => Outgoing::RefuseMtu,
            0x52 => Outgoing::SendWrite,
            // Even numbers are ours. Not a request: commands (0x40) and confirmations.
            _ => {
                self.request_pending |= opcode & 0x41 == 0 && opcode != 0x1e;
                Outgoing::Send
            }
        }
    }
    /// Returns false if the stack must not see the ACL packet. A peer could stop it
    /// with an empty packet, or with answers that nobody asked for.
    pub fn incoming_data(&mut self, packet: &[u8]) -> bool {
        let [_, flags, _, _, data @ ..] = packet else { return false };
        if flags >> 4 & 3 == 1 {
            return !self.dropping;
        }
        self.dropping = !self.is_good(data);
        !self.dropping
    }
    fn is_good(&mut self, data: &[u8]) -> bool {
        let &[len0, len1, cid0, cid1, ref payload @ ..] = data else { return false };
        let len = u16::from_le_bytes([len0, len1]);
        if payload.is_empty() || len > ATT_MTU || payload.len() > len as usize {
            return false;
        }
        if u16::from_le_bytes([cid0, cid1]) != CID_ATT {
            return true;
        }
        match payload[0] {
            0x1b | 0x1d => len >= 3,
            // Other odd numbers are answers.
            opcode if opcode & 1 != 0 => core::mem::take(&mut self.request_pending),
            _ => true,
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

/// Keeps the first bytes of a packet.
struct Head {
    bytes: [u8; 9],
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
                self.filter.with(|f| f.incoming_data(packet.data))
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
                return Ok(P::read_hci(packet.kind, &mut &*packet.data, rx)?);
            }
        }
    }
    async fn write<P: PacketToController>(&self, tx: &P) -> Result<(), TransportError> {
        let mut verdict = Outgoing::Send;
        if P::KIND == PacketKind::AclData {
            let mut head = Head { bytes: [0; 9], len: 0 };
            let _ = tx.write_hci(&mut head);
            verdict = self.filter.with(|f| f.outgoing(&head.bytes[..head.len]));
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
