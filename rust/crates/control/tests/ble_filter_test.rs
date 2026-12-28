//! What the filter in front of `trouble-host` keeps away, and why it is needed.
mod ble_sim;
use ble_sim::*;
use bt_hci::{controller::ExternalController, param::BdAddr};
use bt_hci_transport::Transport;
use embassy_futures::select::{Either3, select3};
use embassy_time::Timer;
use pm_hal::{
    ble::{self, Event, Filter, Incoming, Outgoing},
    fake::{self, ble_port},
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use trouble_host::prelude::*;

/// Connects with `trouble-host` alone, and lets the board send `packet` (ACL).
fn receive_with<T>(transport: T, packet: &[u8])
where
    T: Transport,
    T::Error: From<bt_hci::ReadHciError<core::convert::Infallible>> + core::fmt::Debug,
    ExternalController<T, 4>: Controller<Error = T::Error>,
{
    let controller = ExternalController::<T, 4>::new(transport);
    fake::exec::block_on(async {
        let mut resources: HostResources<DefaultPacketPool, 1, 1> = HostResources::new();
        let stack = trouble_host::new(controller, &mut resources).build();
        let mut runner = stack.runner();
        let host = async {
            let mut central = stack.central();
            let config = ConnectConfig {
                scan_config: ScanConfig {
                    filter_accept_list: &[Address::new(AddrKind::PUBLIC, BdAddr::new(BOARD))],
                    ..Default::default()
                },
                connect_params: RequestedConnParams::default(),
            };
            let connection = central.connect(&config).await.unwrap();
            ble_port::push(packet);
            Timer::after_millis(10).await;
            assert!(connection.is_connected());
        };
        match select3(runner.run(), host, Timer::after_millis(1000)).await {
            Either3::Second(()) => {}
            _ => panic!("the stack stopped"),
        }
    });
}
/// Any device that we connect to could restart the remote with this packet: an ATT
/// packet of length 0. `trouble-host` 0.8 reads its first byte.
#[test]
fn an_empty_packet_stops_the_stack_without_the_filter() {
    let _guard = setup();
    let empty = [2, HANDLE as u8, 0x20, 4, 0, 0, 0, 4, 0];
    receive_with(&ble::open(|_| ()).unwrap(), &empty);

    let port = ble_port::open().unwrap();
    let result = catch_unwind(AssertUnwindSafe(|| receive_with(port, &empty)));
    let message = *result.expect_err("fixed in trouble-host? Then the filter can go").downcast::<String>().unwrap();
    assert!(message.contains("index out of bounds: the len is 0 but the index is 0"), "{message}");
}

fn acl(flags: u8, l2cap_len: u16, cid: u16, payload: &[u8]) -> Vec<u8> {
    let [len, cid] = [l2cap_len.to_le_bytes(), cid.to_le_bytes()];
    let total = (payload.len() + 4).to_le_bytes();
    [&[0x40, flags << 4, total[0], total[1], len[0], len[1], cid[0], cid[1]], payload].concat()
}
const FIRST: u8 = 2;
#[test]
fn answers_pass_only_after_a_request() {
    let mut filter = Filter::default();
    let answer = acl(FIRST, 1, 4, &[0x13]);
    assert_eq!(filter.incoming_data(&answer), Incoming::Drop);
    assert_eq!(filter.outgoing(&[0x40, 0, 9, 0, 5, 0, 4, 0, 0x12]), Outgoing::Send);
    assert_eq!(
        filter.incoming_data(&acl(FIRST, 4, 4, &[0x1b, 1, 0, 9])),
        Incoming::Pass,
        "a notification is no answer"
    );
    assert_eq!(filter.incoming_data(&answer), Incoming::Pass);
    assert_eq!(filter.incoming_data(&answer), Incoming::Drop, "one answer per request");
    // A command and a confirmation need no answer.
    assert_eq!(filter.outgoing(&[0x40, 0, 9, 0, 5, 0, 4, 0, 0x52]), Outgoing::SendWrite);
    assert_eq!(filter.outgoing(&[0x40, 0, 5, 0, 1, 0, 4, 0, 0x1e]), Outgoing::Send);
    assert_eq!(filter.incoming_data(&answer), Incoming::Drop);
    // A disconnect ends a request.
    filter.outgoing(&[0x40, 0, 9, 0, 5, 0, 4, 0, 0x12]);
    assert_eq!(filter.incoming_event(&[0x05, 4, 0, 0x40, 0, 8]), (None, true));
    assert_eq!(filter.incoming_data(&answer), Incoming::Drop);
}
#[test]
fn requests_need_their_length() {
    let mut filter = Filter::default();
    for (opcode, good) in [
        (0x02, vec![3]),
        (0x04, vec![5]),
        (0x06, (7..100).collect()),
        (0x08, vec![7, 21]),
        (0x0a, vec![3]),
        (0x0c, vec![5]),
        (0x0e, (5..100).collect()),
        (0x10, vec![7]),
        (0x12, (3..100).collect()),
        (0x16, (5..100).collect()),
        (0x18, vec![2]),
        (0x1b, (3..100).collect()),
        (0x52, (3..100).collect()),
        (0x1e, vec![]), // we never send an indication
        (0x20, vec![]),
        (0xd2, vec![]),
    ] {
        for len in 1..100 {
            let mut att = vec![0; len];
            att[0] = opcode;
            let wanted = if good.contains(&len) { Incoming::Pass } else { Incoming::Drop };
            assert_eq!(filter.incoming_data(&acl(FIRST, len as u16, 4, &att)), wanted, "{opcode:#x}, {len}");
        }
    }
}
/// The stack then waits for the right answer, and closes the link after 30 s.
#[test]
fn a_short_error_answer_is_no_answer() {
    let mut filter = Filter::default();
    filter.outgoing(&[0x40, 0, 9, 0, 5, 0, 4, 0, 0x12]);
    assert_eq!(filter.incoming_data(&acl(FIRST, 4, 4, &[0x01, 0x12, 1, 0])), Incoming::Drop);
    assert_eq!(filter.incoming_data(&acl(FIRST, 5, 4, &[0x01, 0x12, 1, 0, 0x0e])), Incoming::Pass);
}
#[test]
fn malformed_packets_are_dropped_as_a_whole() {
    let mut filter = Filter::default();
    let next = [0x40, 1 << 4, 2, 0, 1, 2];
    for bad in [
        acl(FIRST, 0, 4, &[]),
        acl(FIRST, 5, 4, &[]),
        acl(FIRST, 257, 4, &[0x1b, 1, 0]),
        acl(FIRST, 1, 4, &[0x1b, 1, 0]),
        acl(FIRST, 2, 4, &[0x1b, 1]),
        vec![0x40, 0x20, 2, 0, 1, 0],
        vec![0x40],
    ] {
        assert_eq!(filter.incoming_data(&bad), Incoming::Drop, "{bad:x?}");
        if bad.len() > 4 {
            assert_eq!(filter.incoming_data(&next), Incoming::Drop, "the rest of {bad:x?}");
        }
        assert_eq!(filter.incoming_data(&acl(FIRST, 9, 4, &[0x1b, 1, 0])), Incoming::Pass, "a good one after it");
        assert_eq!(filter.incoming_data(&next), Incoming::Pass);
    }
}
#[test]
fn reports_what_the_stack_hides() {
    let mut filter = Filter::default();
    assert_eq!(filter.outgoing(&[0x40, 0, 7, 0, 3, 0, 4, 0, 0x02]), Outgoing::RefuseMtu);
    let failed = [0x3e, 19, 1, 0x3e, 0, 0];
    assert_eq!(filter.incoming_event(&failed), (Some(Event::ConnectFailed(0x3e)), true));
    assert_eq!(filter.incoming_event(&[0x3e, 19, 1, 0, 0x40, 0]), (None, true));
    assert_eq!(filter.incoming_event(&[0x3e, 12, 4, 0x3e, 0x40]), (Some(Event::RemoteFeatures(0x3e)), false));
    assert_eq!(filter.incoming_event(&[0x0c, 8, 0, 0x40, 0]), (Some(Event::RemoteVersion(0)), false));
    let updated = Event::ConnUpdated { status: 0, interval: 24, latency: 1, timeout: 400 };
    let packet = [0x3e, 10, 3, 0, 0x40, 0, 24, 0, 1, 0, 0x90, 1];
    assert_eq!(filter.incoming_event(&packet), (Some(updated), true));
    assert_eq!(filter.incoming_event(&packet[..5]), (None, true));
}

/// The answer to a request for the range `start..=end`, in packets of `size` bytes.
fn discover(request: u8, start: u16, end: u16, answer: &[u8], size: usize) -> Incoming {
    let mut filter = Filter::default();
    let [s, e] = [start.to_le_bytes(), end.to_le_bytes()];
    filter.outgoing(&[0x40, 0, 11, 0, 7, 0, 4, 0, request, s[0], s[1], e[0], e[1]]);
    let whole = acl(FIRST, answer.len() as u16, 4, answer)[4..].to_vec();
    for (index, part) in whole.chunks(size).enumerate() {
        let flags = if index == 0 { 0x20 } else { 0x10 };
        let verdict = filter.incoming_data(&[&[0x40, flags, part.len() as u8, 0], part].concat());
        if verdict != Incoming::Pass {
            return verdict;
        }
    }
    // Nothing of the check is left for the next packet.
    assert_eq!(filter.incoming_data(&acl(FIRST, 4, 4, &[0x1b, 0, 0, 0])), Incoming::Pass);
    Incoming::Pass
}
#[test]
fn discovery_answers_need_possible_handles() {
    // A characteristic with a UUID of 16 bits: declaration, properties, value, UUID.
    let characteristic = |at: u16, value: u16| {
        let [a, v] = [at.to_le_bytes(), value.to_le_bytes()];
        vec![a[0], a[1], 0x10, v[0], v[1], 3, 0]
    };
    let list = |items: &[(u16, u16)]| {
        let items: Vec<u8> = items.iter().flat_map(|i| characteristic(i.0, i.1)).collect();
        [&[0x09, 7], &items[..]].concat()
    };
    for size in [5, 6, 9, 200] {
        let check = |request, start, end, answer: &[u8]| discover(request, start, end, answer, size);
        use Incoming::{Bad, Pass};
        // Services.
        assert_eq!(check(0x06, 1, 0xffff, &[0x07, 1, 0, 5, 0, 6, 0, 0xff, 0xff]), Pass);
        assert_eq!(check(0x06, 1, 0xffff, &[0x07]), Bad, "empty");
        assert_eq!(check(0x06, 1, 0xffff, &[0x07, 5, 0, 4, 0]), Bad, "ends before it starts");
        assert_eq!(check(0x06, 1, 0xffff, &[0x07, 5, 0, 9, 0, 9, 0, 10, 0]), Bad, "overlap");
        assert_eq!(check(0x06, 1, 0xffff, &[0x07, 0, 0, 9, 0]), Bad);
        assert_eq!(check(0x06, 7, 0xffff, &[0x07, 5, 0, 9, 0]), Bad, "before the range");
        // Characteristics.
        assert_eq!(check(0x08, 1, 0xffff, &list(&[(2, 3), (4, 5)])), Pass);
        assert_eq!(check(0x08, 1, 0xffff, &list(&[(2, 3), (2, 3)])), Bad, "no progress");
        assert_eq!(check(0x08, 1, 0xffff, &list(&[(2, 1)])), Bad);
        assert_eq!(check(0x08, 1, 0xffff, &list(&[(2, 0xffff)])), Bad);
        assert_eq!(check(0x08, 1, 0xffff, &list(&[(0xffff, 1)])), Bad);
        assert_eq!(check(0x08, 1, 10, &list(&[(11, 12)])), Bad, "after the range");
        assert_eq!(check(0x08, 1, 10, &[0x09, 0, 1, 0]), Bad, "item length");
        // Descriptors.
        assert_eq!(check(0x04, 4, 9, &[0x05, 1, 4, 0, 2, 0x29]), Pass);
        assert_eq!(check(0x04, 1, 0xffff, &[0x05, 1, 0xff, 0xff, 2, 0x29]), Bad);
        assert_eq!(check(0x04, 1, 0xffff, &[0x05, 3, 4, 0, 2, 0x29]), Bad, "format");
        // Errors and other answers are for the stack.
        assert_eq!(check(0x08, 1, 0xffff, &[0x01, 0x08, 1, 0, 0x0a]), Pass);
        assert_eq!(check(0x08, 1, 0xffff, &[0x07, 0, 0, 0, 0]), Pass);
    }
}
