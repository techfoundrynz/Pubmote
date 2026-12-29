//! The HTTP client: the bytes of a request, bodies in all forms, redirects and errors.
mod common;
use common::*;
use pm_hal::EspErr;
use pm_net::http::{Client, Config};

const URL: &str = "https://one.example/a/b.bin?x=1#part";

fn config(url: &str) -> Config<'_> {
    Config { url, timeout_ms: 5000, buffer_size: 64 }
}
/// Opens, reads everything in pieces of `piece` bytes and returns it.
async fn get(script: &Script, piece: usize) -> Result<Vec<u8>, EspErr> {
    let mut client = Client::new(script, &config(URL)).unwrap();
    client.open().await?;
    client.fetch_headers().await?;
    let mut all = Vec::new();
    let mut buf = vec![0; piece];
    loop {
        match client.read(&mut buf).await? {
            0 => break,
            count => all.extend(&buf[..count]),
        }
    }
    if client.is_complete_data_received() { Ok(all) } else { Err(EspErr::INVALID_SIZE) }
}
fn response(steps: Vec<Step>) -> Script {
    Script::new([Ok(steps)])
}
/// Every way to cut `data` in two, plus one byte at a time.
fn cuts(data: &str) -> Vec<Vec<Step>> {
    let mut all: Vec<_> = (1..data.len()).map(|at| vec![text(&data[..at]), text(&data[at..])]).collect();
    all.push(data.chars().map(text).collect());
    all
}

#[test]
fn request_bytes() {
    let _g = pm_hal::fake::start();
    let script = response(vec![text("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")]);
    block_on(async {
        let mut client = Client::new(&script, &config(URL)).unwrap();
        client.set_header("Accept", "application/json");
        client.open().await.unwrap();
        assert_eq!(client.fetch_headers().await, Ok(2));
        assert_eq!(client.status_code(), 200);
        client.close().await;
    });
    let log = script.log.borrow();
    assert_eq!(log.open, 0);
    assert_eq!(log.timeouts, [5000]);
    // The exact lines, which are also those of firmware up to 0.12.
    let expected = "GET /a/b.bin?x=1 HTTP/1.1\r\nUser-Agent: ESP32 HTTP Client/1.0\r\nHost: one.example\r\n\
                    Accept: application/json\r\n\r\n";
    assert_eq!(log.requests, [("one.example".into(), 443, expected.into())]);
}

#[test]
fn urls() {
    let _g = pm_hal::fake::start();
    let script = Script::default();
    for bad in [
        "",
        "one.example",
        "ftp://one.example/",
        "https://",
        "https:///x",
        "https://a b/",
        "https://one.example:0/",
        "https://one.example:99999/",
        "https://one.example:x/",
        "https://one.example/\r\nX: y",
        "https://one.example/ä",
        "https://[::1]/",
    ] {
        assert!(Client::new(&script, &config(bad)).is_none(), "{bad}");
    }
    for (good, host, port, target) in [
        ("https://one.example", "one.example", 443, "/"),
        ("HTTPS://one.example:8443?q", "one.example", 8443, "/?q"),
        ("https://user:word@one.example/p", "one.example", 443, "/p"),
        ("https://good.example@evil.example/p", "evil.example", 443, "/p"),
    ] {
        let script = response(vec![]);
        let mut client = Client::new(&script, &config(good)).unwrap();
        block_on(client.open()).unwrap();
        let log = script.log.borrow();
        assert_eq!((log.requests[0].0.as_str(), log.requests[0].1), (host, port));
        assert!(log.requests[0].2.starts_with(&format!("GET {target} HTTP/1.1\r\n")), "{good}");
    }
}

#[test]
fn plain_http_is_never_connected() {
    let _g = pm_hal::fake::start();
    let script = response(vec![]);
    let mut client = Client::new(&script, &config("http://one.example/")).unwrap();
    assert!(!client.is_https());
    assert_eq!(block_on(client.open()), Err(EspErr::HTTP_INVALID_TRANSPORT));
    assert!(script.log.borrow().requests.is_empty());
}

#[test]
fn body_with_a_length_in_any_pieces() {
    let _g = pm_hal::fake::start();
    let data = "HTTP/1.1 200 OK\r\ncontent-LENGTH:  11 \r\nX: y\r\n\r\nhello world";
    for steps in cuts(data) {
        assert_eq!(block_on(get(&response(steps), 4)).as_deref(), Ok(&b"hello world"[..]));
    }
    // Bytes after the end are not part of the body.
    let longer = format!("{data}HTTP/1.1 500 no\r\n\r\n");
    assert_eq!(block_on(get(&response(vec![text(longer)]), 100)).as_deref(), Ok(&b"hello world"[..]));
}

#[test]
fn chunked_body_in_any_pieces() {
    let _g = pm_hal::fake::start();
    let data = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0001;ext=1\r\n \r\nA\r\nworld12345\r\n\
                0\r\nTrailer: x\r\n\r\n";
    for steps in cuts(data) {
        assert_eq!(block_on(get(&response(steps), 7)).as_deref(), Ok(&b"hello world12345"[..]));
    }
}

#[test]
fn broken_chunks_fail() {
    let _g = pm_hal::fake::start();
    for body in ["x\r\nhello", "5\r\nhelloXX", "-1\r\n", "\r\n", "FFFFFFFFFFFFFFFF\r\n", "5\r\nhello\r\n", "5\r\nhel"] {
        let data = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{body}");
        for steps in cuts(&data) {
            assert!(block_on(get(&response(steps), 100)).is_err(), "{body:?}");
        }
    }
}

#[test]
fn body_until_the_connection_closes() {
    let _g = pm_hal::fake::start();
    let steps = vec![text("HTTP/1.0 200 OK\r\n\r\nhel"), text("lo")];
    assert_eq!(block_on(get(&response(steps), 100)).as_deref(), Ok(&b"hello"[..]));
    let steps = vec![text("HTTP/1.0 200 OK\r\n\r\nhel"), Step::Reset];
    assert!(block_on(get(&response(steps), 100)).is_err());
}

#[test]
fn responses_without_a_body() {
    let _g = pm_hal::fake::start();
    for head in ["204 No Content\r\n", "304 Not Modified\r\nContent-Length: 5\r\n", "200 OK\r\nContent-Length: 0\r\n"] {
        let steps = vec![text(format!("HTTP/1.1 {head}\r\n")), Step::Stall];
        assert_eq!(block_on(get(&response(steps), 100)).as_deref(), Ok(&b""[..]), "{head}");
    }
}

#[test]
fn bad_headers_fail() {
    let _g = pm_hal::fake::start();
    for head in [
        "HTTP/2 200 OK\r\n",
        "HTTP/1.1 2x0 OK\r\n",
        "SSH-2.0\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999999\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n",
        "HTTP/1.1 200 OK\r\nno colon\r\n",
    ] {
        let steps = vec![text(format!("{head}\r\nhello"))];
        assert_eq!(block_on(get(&response(steps), 100)), Err(EspErr::FAIL), "{head}");
    }
    // A server that never ends its headers does not fill the memory.
    let endless = vec![text("HTTP/1.1 200 OK\r\nX: "), text("y".repeat(200_000)), text("\r\n\r\n")];
    assert_eq!(block_on(get(&response(endless), 100)), Err(EspErr::FAIL));
}

#[test]
fn header_failures() {
    let _g = pm_hal::fake::start();
    for (step, error) in [(Step::Stall, EspErr::HTTP_EAGAIN), (Step::Reset, EspErr::FAIL)] {
        assert_eq!(block_on(get(&response(vec![text("HTTP/1.1 200"), step]), 100)), Err(error));
    }
    assert_eq!(block_on(get(&response(vec![text("HTTP/1.1 200")]), 100)), Err(EspErr::FAIL));
    assert_eq!(block_on(get(&Script::default(), 100)), Err(EspErr::HTTP_CONNECT));
}

#[test]
fn body_failures() {
    let _g = pm_hal::fake::start();
    let head = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n";
    block_on(async {
        // Nothing in time, then the rest: the caller decides.
        let script = response(vec![text(head), Step::Stall, text("hello"), Step::Stall, text("world")]);
        let mut client = Client::new(&script, &config(URL)).unwrap();
        client.open().await.unwrap();
        client.fetch_headers().await.unwrap();
        let mut buf = [0; 100];
        assert_eq!(client.read(&mut buf).await, Err(EspErr::HTTP_EAGAIN));
        // A stall after some bytes gives these bytes first.
        assert_eq!(client.read(&mut buf).await, Ok(5));
        assert!(!client.is_complete_data_received());
        assert_eq!(client.read(&mut buf).await, Ok(5));
        assert!(client.is_complete_data_received());
        assert_eq!(client.read(&mut buf).await, Ok(0));
    });
    for end in [Some(Step::Reset), None] {
        let steps = [text(head), text("hello")].into_iter().chain(end).collect();
        assert_eq!(block_on(get(&response(steps), 100)), Err(EspErr::FAIL));
    }
}

#[test]
fn redirects() {
    let _g = pm_hal::fake::start();
    let to =
        |location: &str| vec![text(format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n"))];
    let follow = |location: &str| {
        let script = Script::new([Ok(to(location)), Ok(vec![text("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")])]);
        let result = block_on(async {
            let mut client = Client::new(&script, &config(URL)).unwrap();
            client.open().await.unwrap();
            client.fetch_headers().await.unwrap();
            assert_eq!(client.status_code(), 302);
            client.set_redirection().await?;
            client.close().await;
            client.open().await.unwrap();
            client.fetch_headers().await.unwrap();
            assert_eq!(client.status_code(), 200);
            Ok(())
        });
        let log = script.log.borrow();
        let last = log.requests.last().unwrap();
        (result, last.0.clone(), last.2.lines().take(3).map(String::from).collect::<Vec<_>>())
    };
    let (result, host, lines) = follow("https://two.example/c?signature=%2F");
    assert_eq!((result, host.as_str()), (Ok(()), "two.example"));
    assert_eq!(lines, ["GET /c?signature=%2F HTTP/1.1", "User-Agent: ESP32 HTTP Client/1.0", "Host: two.example"]);
    for location in ["http://one.example/", "/relative", "ftp://one.example/", "//two.example/", "HTTP://one.example"] {
        assert_eq!(follow(location).0, Err(EspErr::HTTP_REDIRECT_DOWNGRADE), "{location}");
    }
    assert_eq!(follow("https://").0, Err(EspErr::INVALID_ARG));

    let script = response(vec![text("HTTP/1.1 302 Found\r\n\r\n")]);
    let mut client = Client::new(&script, &config(URL)).unwrap();
    block_on(async {
        client.open().await.unwrap();
        client.fetch_headers().await.unwrap();
        assert_eq!(client.set_redirection().await, Err(EspErr::INVALID_ARG));
    });
}

#[test]
fn perform() {
    let _g = pm_hal::fake::start();
    let run = |connection| {
        let script = Script::new([connection]);
        let mut client = Client::new(&script, &config(URL)).unwrap();
        let mut body = Vec::new();
        let result = block_on(client.perform(|data| body.extend(data)));
        assert_eq!(script.log.borrow().open, 0);
        (result, client.status_code(), String::from_utf8(body).unwrap())
    };
    let ok = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n";
    assert_eq!(run(Ok(vec![text(ok), text("hello")])), (Ok(()), 200, "hello".into()));
    let missing = "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\ngone";
    assert_eq!(run(Ok(vec![text(missing)])), (Ok(()), 404, "gone".into()));
    assert_eq!(run(Err(EspErr::HTTP_CONNECT)).0, Err(EspErr::HTTP_CONNECT));
    assert_eq!(run(Ok(vec![Step::Stall])).0, Err(EspErr::HTTP_EAGAIN));
    assert_eq!(run(Ok(vec![Step::Reset])).0, Err(EspErr::HTTP_FETCH_HEADER));
    // The end of the connection and a time limit have different codes.
    assert_eq!(run(Ok(vec![text(ok), text("he"), Step::Reset])).0, Err(EspErr::HTTP_INCOMPLETE_DATA));
    assert_eq!(run(Ok(vec![text(ok), text("he"), Step::Stall])).0, Err(EspErr::HTTP_READ_TIMEOUT));
    assert_eq!(run(Ok(vec![text(ok), text("he")])).0, Err(EspErr::HTTP_CONNECTION_CLOSED));
}
