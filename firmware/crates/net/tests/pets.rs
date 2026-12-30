//! The download of a pet against scripted servers.
mod common;
use common::*;
use pm_core::pets::*;
use pm_hal::{EspErr, EspResult};
use pm_net::pets::*;
use std::cell::RefCell;

const SERVER: &str = "https://api.example";

fn answer(status: &str, body: &[u8]) -> Step {
    let mut all = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    all.extend(body);
    Step::Data(all)
}
fn catalog() -> Step {
    answer("200 OK", br#"{"page":3,"pages":9,"pets":[{"id":"cat","name":"Cat"}]}"#)
}
/// The pixels of each row have its number.
fn pet() -> Vec<u8> {
    let rows = (0..PET_ROWS as u8).flat_map(|row| vec![row; PET_ROW_BYTES]);
    PET_HEADER.into_iter().chain(rows).collect()
}
/// The result, and what the page got: the name, then the number of each row.
fn run(script: &Script, wanted: impl Fn(usize) -> bool) -> (EspResult, Vec<String>) {
    let shown = RefCell::new(Vec::new());
    let result = block_on(download_pet(
        script,
        SERVER,
        3,
        || wanted(shown.borrow().len()),
        |part| {
            shown.borrow_mut().push(match part {
                Part::Info(pet) => format!("{} {}", pet.name, pet.pages),
                Part::Row(row) => {
                    assert!(row.len() == PET_ROW_BYTES && row.iter().all(|byte| *byte == row[0]));
                    row[0].to_string()
                }
            });
        },
    ));
    assert_eq!(script.log.borrow().open, 0, "the connection is closed");
    (result, shown.into_inner())
}

#[test]
fn downloads_all_rows_over_one_connection() {
    let script = Script::new([Ok(vec![catalog(), answer("200 OK", &pet())])]);
    let (result, shown) = run(&script, |_| true);
    assert_eq!(result, Ok(()));
    assert_eq!(shown, ["Cat 9", "0", "1", "2", "3", "4", "5", "6", "7", "8"]);
    let log = script.log.borrow();
    let requests: Vec<&str> = log.requests[0].2.lines().filter(|line| line.starts_with("GET")).collect();
    assert_eq!(requests, ["GET /pets/catalog?page=3&pageSize=1 HTTP/1.1", "GET /pets/cat.pet HTTP/1.1"]);
}
#[test]
fn stops_when_the_user_wants_something_else() {
    let script = Script::new([Ok(vec![catalog(), answer("200 OK", &pet())])]);
    let (result, shown) = run(&script, |parts| parts < 3);
    assert_eq!((result, shown.len()), (Err(EspErr::INVALID_STATE), 3));
    let script = Script::new([]);
    assert_eq!(run(&script, |_| false), (Err(EspErr::INVALID_STATE), vec![]));
}
#[test]
fn refuses_bad_answers() {
    let mut wrong_header = pet();
    wrong_header[8] = 47;
    let mut too_long = pet();
    too_long.push(0);
    for (pet, error) in [
        (answer("404 Not Found", b"{}"), EspErr::INVALID_RESPONSE),
        (answer("200 OK", &wrong_header), EspErr::INVALID_RESPONSE),
        (answer("200 OK", &pet()[..PET_ROW_BYTES * 3]), EspErr::INVALID_SIZE),
        (answer("200 OK", &too_long), EspErr::INVALID_SIZE),
        (Step::Stall, EspErr::HTTP_EAGAIN),
        (Step::Reset, EspErr::FAIL),
    ] {
        assert_eq!(run(&Script::new([Ok(vec![catalog(), pet])]), |_| true).0, Err(error));
    }
    for (catalog, error) in [
        (answer("503 Busy", b"{}"), EspErr::INVALID_RESPONSE),
        (answer("200 OK", b"{}"), EspErr::INVALID_RESPONSE),
        (answer("200 OK", &[b' '; 2000]), EspErr::INVALID_RESPONSE),
    ] {
        assert_eq!(run(&Script::new([Ok(vec![catalog])]), |_| true), (Err(error), vec![]));
    }
}
