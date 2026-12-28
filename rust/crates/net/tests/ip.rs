//! The IP stack with a simulated network: DHCP, DNS, TCP, and the whole update client on top of it.
#[path = "common/https.rs"]
mod https;
#[path = "common/router.rs"]
mod router;

use embassy_net::{Stack, tcp::TcpSocket};
use embassy_time::Timer;
use pm_hal::fake::{exec, flash, log, wifi_sta};
use pm_hal::{EspErr, time::now_ms};
use pm_net::ip::TcpStream;
use pm_net::stream::{Stream, StreamErr};
use pm_net::update::*;
use pm_net::wifi::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::MutexGuard;

const HOST: &str = router::HOSTS[0];

struct Test {
    stack: Stack<'static>,
    seen: Rc<RefCell<router::Seen>>,
    _guard: MutexGuard<'static, ()>,
}
/// Connected to the test network.
fn connected() -> Test {
    let _guard = pm_hal::fake::start();
    pm_net::wifi::reset();
    let (stack, seen) = router::start();
    exec::spawn(wifi_task());
    exec::spawn(net_driver_task());
    exec::spawn(net_task());
    exec::block_on(async {
        wifi_init().await.unwrap();
        wifi_sta::set_link(true);
        wifi_connect_to_network("ap", "password").await.unwrap();
    });
    Test { stack, seen, _guard }
}
impl Test {
    /// A server for one connection.
    fn listen(&self, port: u16, run: impl AsyncFnOnce(&mut TcpSocket<'_>) + 'static) {
        let stack = self.stack;
        exec::spawn(async move {
            let (mut rx, mut tx) = (vec![0; 16384], vec![0; 16384]);
            let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
            socket.accept(port).await.unwrap();
            run(&mut socket).await;
            socket.close();
            let _ = socket.flush().await;
        });
    }
}

#[test]
fn data_in_both_directions() {
    let t = connected();
    // More than fits into the buffers of one side.
    let sent: Vec<u8> = (0..100_000u32).map(|i| (i * 7) as u8).collect();
    let expected = sent.clone();
    t.listen(1234, async move |socket| {
        let mut data = vec![0; 1000];
        let mut left = expected.len();
        while left > 0 {
            let count = socket.read(&mut data).await.unwrap();
            assert!(count > 0);
            let mut echo = &data[..count];
            while !echo.is_empty() {
                echo = &echo[socket.write(echo).await.unwrap()..];
            }
            left -= count;
        }
    });
    exec::block_on(async {
        let mut stream = TcpStream::connect(HOST, 1234, 5000).await.unwrap();
        let mut received: Vec<u8> = Vec::new();
        let mut buffer = vec![0; 8000];
        for part in sent.chunks(3000) {
            stream.write_all(part, 5000).await.unwrap();
            let until = received.len() + part.len();
            while received.len() < until {
                let count = stream.read(&mut buffer, 5000).await.unwrap();
                assert!(count > 0);
                received.extend(&buffer[..count]);
            }
        }
        assert!(received == sent);
        // The server is done and closes.
        assert_eq!(stream.read(&mut buffer, 5000).await, Ok(0));
    });
    assert_eq!(t.seen.borrow().lookups, [HOST]);
}
#[test]
fn time_limit_of_a_read() {
    let t = connected();
    t.listen(1234, async |socket| {
        Timer::after_millis(3000).await;
        socket.write(b"late").await.unwrap();
        socket.flush().await.unwrap();
        Timer::after_secs(100).await;
    });
    exec::block_on(async {
        let mut stream = TcpStream::connect(HOST, 1234, 5000).await.unwrap();
        let start = now_ms();
        let mut buffer = [0; 10];
        assert_eq!(stream.read(&mut buffer, 2000).await, Err(StreamErr::Timeout));
        assert_eq!(now_ms() - start, 2000);
        // Still usable.
        assert_eq!(stream.read(&mut buffer, 2000).await, Ok(4));
        assert_eq!(&buffer[..4], b"late");
    });
}
#[test]
fn failed_connections() {
    let _t = connected();
    exec::block_on(async {
        assert_eq!(TcpStream::connect("unknown.example", 443, 5000).await.err(), Some(StreamErr::Failed));
        assert!(log::lines().iter().any(|l| l.contains("couldn't get hostname for :unknown.example:")));
        // Nobody listens there.
        assert_eq!(TcpStream::connect(HOST, 99, 5000).await.err(), Some(StreamErr::Failed));
        wifi_sta::set_link(false);
        let start = now_ms();
        assert!(TcpStream::connect(HOST, 443, 5000).await.is_err());
        assert!(now_ms() - start <= 19_000, "{}", now_ms() - start);
    });
}
#[test]
fn one_connection_at_a_time_and_a_new_one_afterwards() {
    let t = connected();
    for port in [1, 2, 3] {
        t.listen(port, async |socket| {
            let _ = socket.read(&mut [0; 10]).await;
        });
    }
    exec::block_on(async {
        for port in [1, 2, 3] {
            let stream = TcpStream::connect(HOST, port, 5000).await.unwrap();
            assert_eq!(TcpStream::connect(HOST, 9, 5000).await.err(), Some(StreamErr::Failed));
            drop(stream);
        }
    });
}
#[test]
fn dropped_wait_does_not_mix_up_the_answers() {
    let t = connected();
    t.listen(1234, async |socket| {
        Timer::after_millis(500).await;
        socket.write(b"one").await.unwrap();
        socket.flush().await.unwrap();
        Timer::after_secs(100).await;
    });
    t.listen(1235, async |socket| {
        socket.write(b"two").await.unwrap();
        socket.flush().await.unwrap();
        Timer::after_secs(100).await;
    });
    exec::block_on(async {
        let mut buffer = [0; 10];
        let mut stream = TcpStream::connect(HOST, 1234, 5000).await.unwrap();
        let read = Box::pin(stream.read(&mut buffer, 5000));
        embassy_futures::select::select(Timer::after_millis(100), read).await;
        drop(stream);
        let mut stream = TcpStream::connect(HOST, 1235, 5000).await.unwrap();
        assert_eq!(stream.read(&mut buffer, 5000).await, Ok(3));
        assert_eq!(&buffer[..3], b"two");
    });
}

// ---- The update client over the whole stack ---------------------------------------------

struct Always;
impl OtaControl for Always {
    fn cancelled(&self) -> bool {
        false
    }
    fn begin_commit(&self) -> bool {
        true
    }
}
fn image() -> Vec<u8> {
    let text = include_str!("../../../tests/golden/ota/image_check.txt");
    let hex = text.lines().next().unwrap().strip_prefix("image ").unwrap();
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}
const ASSET: &str = "https://github.com/techfoundrynz/Pubmote/releases/download/v9.0.0/x.bin";

#[test]
fn update_from_the_list_to_the_boot_selection() {
    let t = connected();
    https::start(t.stack, |request| {
        let line = request.lines().next().unwrap();
        match line {
            "GET /ota/v1/releases?board=some_board HTTP/1.1" => {
                let stable = format!(r#"{{"url":"{ASSET}","tag":"v9.0.0"}}"#);
                https::ok(format!(r#"{{"stable":{stable},"prerelease":null,"nightly":null}}"#).as_bytes())
            }
            "GET /techfoundrynz/Pubmote/releases/download/v9.0.0/x.bin HTTP/1.1" => {
                https::redirect("https://files.example/signed?x=1")
            }
            "GET /signed?x=1 HTTP/1.1" => https::ok(&image()),
            _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
        }
    });
    exec::block_on(async {
        let assets = fetch_all_asset_urls("some_board").await.unwrap();
        let stable = assets.stable.unwrap();
        assert_eq!((&*stable.url, &*stable.tag), (ASSET, "v9.0.0"));
        assert_eq!(fetch_all_asset_urls("other_board").await, Err(EspErr::INVALID_RESPONSE));
        assert_eq!(apply_ota(&stable.url, |_| {}, &Always).await, Ok(()));
    });
    assert_eq!(pm_hal::flash::boot_partition().unwrap().address, 0x70_0000);
    assert_eq!(flash::content(0x70_0000, image().len() as u32), image());
    let seen = t.seen.borrow();
    assert_eq!(seen.lookups, ["api.pubmote.com", "api.pubmote.com", "github.com", "files.example"]);
}
#[test]
fn download_of_several_records_and_segments() {
    let t = connected();
    // Not an image, so the check at the end refuses it, but all of it must arrive.
    let data: Vec<u8> = (0..300_000u32).map(|i| if i == 0 { 0xE9 } else { (i / 3) as u8 }).collect();
    let body = data.clone();
    https::start(t.stack, move |_| https::ok(&body));
    let result = exec::block_on(apply_ota(ASSET, |_| {}, &Always));
    assert_eq!(result, Err(EspErr::OTA_VALIDATE_FAILED));
    assert!(flash::content(0x70_0000, 300_000) == data);
    assert_eq!(pm_hal::flash::boot_partition().unwrap().address, 0x1_0000);
}
#[test]
fn lost_network_during_the_download() {
    let t = connected();
    https::start(t.stack, |_| https::ok(&vec![0xE9; 1_000_000]));
    let lost = Rc::new(Cell::new(0));
    let at = lost.clone();
    exec::spawn(async move {
        while flash::content(0x70_4000, 1) == [0xff] {
            Timer::after_millis(1).await;
        }
        wifi_sta::set_link(false);
        at.set(now_ms());
    });
    // The address goes with the link, and that ends the connection, as in lwIP.
    assert_eq!(exec::block_on(apply_ota(ASSET, |_| {}, &Always)), Err(EspErr::FAIL));
    assert!(now_ms() - lost.get() < 100, "no wait for a time limit");
    assert_eq!(pm_hal::flash::boot_partition().unwrap().address, 0x1_0000);
}
#[test]
fn server_with_an_unknown_certificate() {
    let t = connected();
    https::start(t.stack, |_| https::ok(b"{}"));
    pm_net::tls::fake::reset();
    assert_eq!(exec::block_on(fetch_all_asset_urls("some_board")), Err(EspErr::HTTP_CONNECT));
}
