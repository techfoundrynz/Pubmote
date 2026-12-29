//! The update client against scripted servers and the fake flash (tests/radio/ota_test.c and more).
mod common;
use common::*;
use pm_hal::{EspErr, EspResult, fake, fake::exec, flash};
use pm_net::update::*;
use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

const URL: &str = "https://github.com/techfoundrynz/Pubmote/releases/download/v1.0.0/test.bin";
const APP0: u32 = 0x1_0000;
const APP1: u32 = 0x70_0000;
const SLOT: usize = 0x6F_0000;

static PROGRESS: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn progress(text: &str) {
    PROGRESS.lock().unwrap().push(text.into());
}
fn shown() -> Vec<String> {
    std::mem::take(&mut PROGRESS.lock().unwrap())
}

/// Cancels when it is asked for the n-th time, and may refuse the last step.
struct Control {
    questions: AtomicU32,
    cancel_at: u32,
    allow_commit: bool,
    committed: AtomicBool,
}
fn control(cancel_at: u32, allow_commit: bool) -> Control {
    Control { questions: AtomicU32::new(0), cancel_at, allow_commit, committed: AtomicBool::new(false) }
}
impl OtaControl for Control {
    fn cancelled(&self) -> bool {
        assert!(!self.committed.load(SeqCst), "asked after the last step was claimed");
        self.questions.fetch_add(1, SeqCst) + 1 >= self.cancel_at
    }
    fn begin_commit(&self) -> bool {
        self.committed.store(true, SeqCst);
        self.allow_commit
    }
}
const NEVER: u32 = u32::MAX;

/// A small image that the original ESP-IDF code accepts.
fn image() -> Vec<u8> {
    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/ota/image_check.txt");
    let text = fs::read_to_string(golden).unwrap();
    let hex = text.lines().next().unwrap().strip_prefix("image ").unwrap();
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}
/// Starts like an image but is not one.
fn noise(length: usize) -> Vec<u8> {
    (0..length).map(|i| if i == 0 { 0xE9 } else { i as u8 }).collect()
}
fn head(status: &str, headers: &str) -> Step {
    text(format!("HTTP/1.1 {status}\r\n{headers}\r\n"))
}
fn ok(length: usize) -> Step {
    head("200 OK", &format!("Content-Length: {length}\r\n"))
}
fn redirect(status: u32, to: &str) -> EspResult<Vec<Step>> {
    Ok(vec![head(&format!("{status} Moved"), &format!("Location: {to}\r\nContent-Length: 0\r\n"))])
}
fn run(script: &Script, control: &Control) -> EspResult {
    shown();
    let result = exec::block_on(install(script, URL, progress, control));
    assert_eq!(script.log.borrow().open, 0, "every connection is closed");
    result
}
fn boot() -> u32 {
    flash::boot_partition().unwrap().address
}
/// The update must fail with `error` and leave the boot selection alone.
#[track_caller]
fn fails(steps: Vec<Step>, error: EspErr) {
    assert_eq!(run(&Script::new([Ok(steps)]), &control(NEVER, true)), Err(error));
    assert_eq!(boot(), APP0);
    let line = format!("OTA stopped: {error}");
    assert!(fake::log::lines().iter().any(|l| l.contains(&line)));
}

#[test]
fn installs_an_image() {
    let _g = fake::start();
    let image = image();
    let script = Script::new([Ok(vec![ok(image.len()), Step::Data(image.clone())])]);
    assert_eq!(run(&script, &control(NEVER, true)), Ok(()));
    assert_eq!(boot(), APP1);
    assert_eq!(fake::flash::content(APP1, image.len() as u32), image);
    let kb = image.len() / 1024;
    let progress = format!("Downloading...\n100%\n{kb}/{kb} KB");
    assert_eq!(shown(), ["Connecting to server...", &progress, "Download complete\nValidating..."]);
    let log = script.log.borrow();
    assert_eq!(log.timeouts, [5000]);
    assert!(log.requests[0].2.starts_with("GET /techfoundrynz/Pubmote/releases/download/v1.0.0/test.bin HTTP/1.1\r\n"));
}
#[test]
fn unknown_length() {
    let _g = fake::start();
    let image = image();
    let chunked = head("200 OK", "Transfer-Encoding: chunked\r\n");
    let size = text(format!("{:x}\r\n", image.len()));
    let script = Script::new([Ok(vec![chunked, size, Step::Data(image), text("\r\n0\r\n\r\n")])]);
    assert_eq!(run(&script, &control(NEVER, true)), Ok(()));
    assert_eq!(boot(), APP1);
}
#[test]
fn whole_image_together_with_the_headers() {
    let _g = fake::start();
    let mut all = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", image().len()).into_bytes();
    all.extend(image());
    assert_eq!(run(&Script::new([Ok(vec![Step::Data(all)])]), &control(NEVER, true)), Ok(()));
    assert_eq!(boot(), APP1);
}
#[test]
fn cancel_at_every_question() {
    let _g = fake::start();
    let mut at = 1;
    // Three pieces, so that it can be cancelled before, between and after them.
    loop {
        let redirected = redirect(302, "https://files.example/a");
        let data = Ok(vec![ok(12288), Step::Data(noise(12288))]);
        let control = control(at, true);
        let script = Script::new([redirected, data]);
        let result = run(&script, &control);
        assert_eq!(boot(), APP0);
        if at > control.questions.load(SeqCst) {
            // Ran to its end, where the image check refuses it.
            assert_eq!(result, Err(EspErr::OTA_VALIDATE_FAILED));
            break;
        }
        assert_eq!(result, Err(EspErr::INVALID_STATE), "question {at}");
        assert!(!control.committed.load(SeqCst));
        assert_eq!(control.questions.load(SeqCst), at, "stops at once");
        if at == 1 {
            assert!(script.log.borrow().requests.is_empty() && shown().is_empty());
        }
        at += 1;
    }
    // First, 2 connections with 3 each, before the write, 2 for each of 4 reads, the last step.
    assert_eq!(at, 1 + 2 * 3 + 1 + 2 * 4 + 1 + 1);
}
#[test]
fn refused_last_step() {
    let _g = fake::start();
    let script = Script::new([Ok(vec![ok(image().len()), Step::Data(image())])]);
    assert_eq!(run(&script, &control(NEVER, false)), Err(EspErr::INVALID_STATE));
    assert_eq!(boot(), APP0);
    assert!(!shown().iter().any(|t| t.contains("Validating")));
}
#[test]
fn broken_downloads() {
    let _g = fake::start();
    let part = || Step::Data(noise(5000));
    // The bytes in front of the first stall still count.
    fails(vec![ok(8192), part(), Step::Stall, Step::Stall], EspErr::TIMEOUT);
    fails(vec![ok(8192), Step::Stall], EspErr::TIMEOUT);
    fails(vec![ok(8192), part(), Step::Reset], EspErr::FAIL);
    fails(vec![ok(8192), part()], EspErr::FAIL);
    fails(vec![Step::Stall], EspErr::FAIL);
    fails(vec![text("nonsense\r\n\r\n")], EspErr::FAIL);
    fails(vec![ok(0)], EspErr::INVALID_RESPONSE);
    fails(vec![ok(3), text("<ht")], EspErr::OTA_VALIDATE_FAILED);
    fails(vec![ok(8192), Step::Data(noise(8192))], EspErr::OTA_VALIDATE_FAILED);
    assert_eq!(run(&Script::new([]), &control(NEVER, true)), Err(EspErr::HTTP_CONNECT));
}
#[test]
fn bad_status() {
    let _g = fake::start();
    for status in ["404 Not Found", "500 Error", "204 No Content", "300 Choices", "304 Same"] {
        fails(vec![head(status, "Location: https://a.example/\r\n")], EspErr::INVALID_RESPONSE);
    }
}
#[test]
fn image_too_large() {
    let _g = fake::start();
    fails(vec![ok(SLOT + 1)], EspErr::INVALID_SIZE);
    // Only noticed on the way when the server does not tell.
    let unknown = head("200 OK", "Connection: close\r\n");
    fails(vec![unknown, Step::Data(noise(SLOT + 1))], EspErr::INVALID_SIZE);
}
#[test]
fn flash_errors() {
    let _g = fake::start();
    fake::flash::fail_after(Some(3));
    fails(vec![ok(12288), Step::Data(noise(12288))], EspErr::FLASH_OP_FAIL);
}
#[test]
fn redirects() {
    let _g = fake::start();
    let last = || Ok(vec![ok(image().len()), Step::Data(image())]);
    let to = "https://files.example/x.bin?sig=1";
    for status in [301, 302, 303, 307, 308] {
        fake::flash::reset();
        let script = Script::new([redirect(status, to), last()]);
        assert_eq!(run(&script, &control(NEVER, true)), Ok(()));
        assert_eq!(boot(), APP1);
        let log = script.log.borrow();
        assert_eq!((&*log.requests[1].0, log.requests[1].1), ("files.example", 443));
        assert!(log.requests[1].2.starts_with("GET /x.bin?sig=1 "));
    }
    fake::flash::reset();
    let hops = |count: usize| Script::new((0..count).map(|_| redirect(302, to)).chain([last()]));
    assert_eq!(run(&hops(10), &control(NEVER, true)), Ok(()));
    fake::flash::reset();
    assert_eq!(run(&hops(11), &control(NEVER, true)), Err(EspErr::INVALID_RESPONSE));
    assert_eq!(boot(), APP0);
    // Never away from https.
    let script = Script::new([redirect(302, "http://files.example/x.bin"), last()]);
    assert_eq!(run(&script, &control(NEVER, true)), Err(EspErr::HTTP_REDIRECT_DOWNGRADE));
    assert_eq!((boot(), script.log.borrow().requests.len()), (APP0, 1));
    fails(vec![head("302 Found", "")], EspErr::INVALID_ARG);
}
#[test]
fn foreign_address() {
    let _g = fake::start();
    let script = Script::new([]);
    let result = exec::block_on(install(&script, "https://evil.example/a.bin", progress, &control(NEVER, true)));
    assert_eq!(result, Err(EspErr::INVALID_ARG));
    assert!(script.log.borrow().requests.is_empty());
}

// ---- Release list -------------------------------------------------------------------

const LIST: &str = "https://api.example/ota/v1/releases?board=x";
fn list(steps: Vec<Step>) -> EspResult<AssetUrls> {
    exec::block_on(fetch_manifest(&Script::new([Ok(steps)]), LIST))
}
/// A list of this many bytes.
fn sized(length: usize) -> String {
    let start = format!(r#"{{"stable":{{"url":"{URL}","tag":"v1.0.0"}},"prerelease":null,"nightly":null}}"#);
    format!("{start}{}", " ".repeat(length - start.len()))
}

#[test]
fn release_list() {
    let _g = fake::start();
    let script = Script::new([Ok(vec![ok(300), text(sized(300))])]);
    let assets = exec::block_on(fetch_manifest(&script, LIST)).unwrap();
    assert_eq!(assets.stable, Some(Asset { url: URL.into(), tag: "v1.0.0".into() }));
    let log = script.log.borrow();
    assert_eq!(log.timeouts, [15000]);
    assert!(log.requests[0].2.contains("GET /ota/v1/releases?board=x HTTP/1.1\r\n"));
    assert!(log.requests[0].2.contains("Accept: application/json\r\n"));
}
#[test]
fn release_list_errors() {
    let _g = fake::start();
    assert!(list(vec![ok(2047), text(sized(2047))]).is_ok());
    assert_eq!(list(vec![ok(2048), text(sized(2048))]), Err(EspErr::INVALID_RESPONSE));
    assert_eq!(
        list(vec![head("503 Busy", "Content-Length: 300\r\n"), text(sized(300))]),
        Err(EspErr::INVALID_RESPONSE)
    );
    assert_eq!(list(vec![ok(5), text("hello")]), Err(EspErr::INVALID_RESPONSE));
    let none = r#"{"stable":null,"prerelease":null,"nightly":null}"#;
    assert_eq!(list(vec![ok(none.len()), text(none)]), Err(EspErr::NOT_FOUND));
    assert_eq!(list(vec![ok(300), text("{"), Step::Stall]), Err(EspErr::HTTP_READ_TIMEOUT));
    assert_eq!(list(vec![Step::Reset]), Err(EspErr::HTTP_FETCH_HEADER));
    assert_eq!(exec::block_on(fetch_all_asset_urls("Not-A-Board")), Err(EspErr::INVALID_ARG));
}
