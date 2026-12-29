//! A router for the fake Wi-Fi station: DHCP, DNS, and room for TCP servers. The simulator uses it too.
#![allow(dead_code, reason = "every test file uses a part")]
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config, Ipv4Address, Ipv4Cidr, Runner, Stack, StackResources, StaticConfigV4};
use pm_hal::fake::{exec, wifi_sta};
use pm_hal::wifi_sta::Interface;
use std::cell::RefCell;
use std::net::Ipv4Addr;
use std::rc::Rc;

pub const ROUTER: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);
pub const STATION: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 23);
/// The names that the DNS server knows. All of them are the router itself.
pub const HOSTS: [&str; 4] = ["test.example", "api.pubmote.com", "github.com", "files.example"];

#[derive(Default)]
pub struct Seen {
    /// DHCP message types from the station.
    pub dhcp: Vec<u8>,
    /// How many of the next messages to the DHCP server get lost.
    pub lost: usize,
    pub host_name: String,
    pub lookups: Vec<String>,
}

/// The router's own IP stack. Somebody must run its second part.
pub fn network() -> (Stack<'static>, Runner<'static, Interface>) {
    let config = Config::ipv4_static(StaticConfigV4 {
        address: Ipv4Cidr::new(ROUTER, 24),
        gateway: None,
        dns_servers: Default::default(),
    });
    let resources = Box::leak(Box::new(StackResources::<8>::new()));
    embassy_net::new(wifi_sta::other_end(), config, resources, 1)
}
/// The access point must also let the station in: [`wifi_sta::set_link`].
pub fn start() -> (Stack<'static>, Rc<RefCell<Seen>>) {
    let (stack, mut runner) = network();
    let seen = Rc::new(RefCell::new(Seen::default()));
    exec::spawn(async move { runner.run().await });
    exec::spawn(dhcp(stack, seen.clone()));
    exec::spawn(dns(stack, seen.clone()));
    (stack, seen)
}
pub async fn dhcp(stack: Stack<'static>, seen: Rc<RefCell<Seen>>) {
    serve(stack, 67, seen, dhcp_answer).await;
}
pub async fn dns(stack: Stack<'static>, seen: Rc<RefCell<Seen>>) {
    serve(stack, 53, seen, dns_answer).await;
}

async fn serve(stack: Stack<'static>, port: u16, seen: Rc<RefCell<Seen>>, answer: fn(&[u8], &mut Seen) -> Vec<u8>) {
    let (mut rx_meta, mut tx_meta) = ([PacketMetadata::EMPTY; 4], [PacketMetadata::EMPTY; 4]);
    let (mut rx, mut tx) = ([0; 4096], [0; 4096]);
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx, &mut tx_meta, &mut tx);
    socket.bind(port).unwrap();
    let mut packet = [0; 1500];
    loop {
        let (len, from) = socket.recv_from(&mut packet).await.unwrap();
        if port == 67 && seen.borrow().lost > 0 {
            seen.borrow_mut().lost -= 1;
            continue;
        }
        let answer = answer(&packet[..len], &mut seen.borrow_mut());
        // A station without an address can only hear a broadcast.
        if port == 67 {
            socket.send_to(&answer, (Ipv4Address::BROADCAST, 68)).await.unwrap();
        } else {
            socket.send_to(&answer, from).await.unwrap();
        }
    }
}
fn dhcp_answer(request: &[u8], seen: &mut Seen) -> Vec<u8> {
    let mut kind = 0;
    let mut options = &request[240..];
    while let [code, len, rest @ ..] = options
        && *code != 255
    {
        let (value, next) = rest.split_at((*len).into());
        match code {
            53 => kind = value[0],
            12 => seen.host_name = String::from_utf8(value.to_vec()).unwrap(),
            _ => {}
        }
        options = next;
    }
    seen.dhcp.push(kind);
    let mut answer = request[..240].to_vec();
    answer[0] = 2;
    answer[16..20].copy_from_slice(&STATION.octets());
    // Discover gets an offer, a request gets its acknowledgment.
    answer.extend([53, 1, if kind == 1 { 2 } else { 5 }]);
    for (code, value) in [(54, ROUTER.octets()), (1, [255, 255, 255, 0]), (3, ROUTER.octets()), (6, ROUTER.octets())] {
        answer.extend([code, 4]);
        answer.extend(value);
    }
    answer.extend([51, 4]);
    answer.extend(86400u32.to_be_bytes());
    answer.push(255);
    answer
}
fn dns_answer(request: &[u8], seen: &mut Seen) -> Vec<u8> {
    let mut labels = Vec::new();
    let mut rest = &request[12..];
    while rest[0] != 0 {
        let (label, next) = rest[1..].split_at(rest[0].into());
        labels.push(String::from_utf8(label.to_vec()).unwrap());
        rest = next;
    }
    let name = labels.join(".");
    let question_end = request.len() - rest.len() + 5;
    let mut answer = request[..question_end].to_vec();
    let known = HOSTS.contains(&&*name);
    // Response, recursion available, and "no such name" for all others.
    answer[2..4].copy_from_slice(if known { &[0x81, 0x80] } else { &[0x81, 0x83] });
    answer[6..12].copy_from_slice(&[0, known.into(), 0, 0, 0, 0]);
    if known {
        answer.extend([0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
        answer.extend(ROUTER.octets());
    }
    seen.lookups.push(name);
    answer
}
