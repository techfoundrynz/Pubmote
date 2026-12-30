//! The download of a pet against scripted servers.
mod common;
use common::*;
use pm_core::{pet_player::Animation, pets::*};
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
fn pet() -> Vec<u8> {
    test_file(|animation, column| (animation * 10 + column) as u8)
}
/// The result, and what the page got.
fn run(script: &Script, wanted: impl Fn(usize) -> bool) -> (EspResult, Vec<String>) {
    let (shown, progress) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
    let result = block_on(download_pet(
        script,
        SERVER,
        &catalog_url(SERVER, "a cat", 3),
        || wanted(shown.borrow().len()),
        |part| {
            shown.borrow_mut().push(match part {
                Part::Progress(percent) => return progress.borrow_mut().push(percent),
                Part::Info(pet) => format!("{} {}", pet.name, pet.pages),
                Part::Preview(picture) => {
                    assert!(picture.frame(Animation::Idle, 5).all(|color| color == [5, 200, 0, 255]));
                    "preview".into()
                }
                Part::Picture(picture, file) => {
                    assert!(picture.frame(Animation::Review, 5).all(|color| color == [85, 200, 0, 255]));
                    assert!(*file == pet());
                    "picture".into()
                }
            });
        },
    ));
    assert_eq!(script.log.borrow().open, 0, "the connection is closed");
    let progress = progress.into_inner();
    assert!(progress.is_sorted() && progress.iter().all(|percent| percent % 5 == 0 && *percent < 100), "{progress:?}");
    assert!(result.is_err() || progress.len() > 2);
    (result, shown.into_inner())
}

#[test]
fn downloads_a_pet_over_one_connection() {
    let script = Script::new([Ok(vec![catalog(), answer("200 OK", &pet())])]);
    let (result, shown) = run(&script, |_| true);
    assert_eq!(result, Ok(()));
    assert_eq!(shown, ["Cat 9", "preview", "picture"]);
    let log = script.log.borrow();
    let requests: Vec<&str> = log.requests[0].2.lines().filter(|line| line.starts_with("GET")).collect();
    let picture = format!("GET /pets/{}/cat.png HTTP/1.1", PET_FRAME.0);
    assert_eq!(requests, ["GET /pets/catalog?page=3&pageSize=1&q=a%20cat HTTP/1.1", &picture]);
}
#[test]
fn stops_when_the_user_wants_something_else() {
    let script = Script::new([Ok(vec![catalog(), answer("200 OK", &pet())])]);
    let (result, shown) = run(&script, |parts| parts < 1);
    assert_eq!((result, shown), (Err(EspErr::INVALID_STATE), vec!["Cat 9".into()]));
    let script = Script::new([]);
    assert_eq!(run(&script, |_| false), (Err(EspErr::INVALID_STATE), vec![]));
}
#[test]
fn refuses_bad_answers() {
    let mut wrong_width = pet();
    wrong_width[19] += 1;
    for (pet, error) in [
        (answer("502 Bad Gateway", b"{}"), EspErr::INVALID_RESPONSE),
        (answer("200 OK", &wrong_width), EspErr::INVALID_RESPONSE),
        (answer("200 OK", &pet()[..pet().len() / 2]), EspErr::INVALID_RESPONSE),
        (answer("200 OK", b""), EspErr::INVALID_SIZE),
        (answer("200 OK", &vec![0; PET_FILE_MAX + 1]), EspErr::INVALID_SIZE),
        (Step::Data(b"HTTP/1.1 200 OK\r\nContent-Length: 9000\r\n\r\nshort".to_vec()), EspErr::INVALID_SIZE),
        (Step::Stall, EspErr::HTTP_EAGAIN),
        (Step::Reset, EspErr::FAIL),
    ] {
        assert_eq!(run(&Script::new([Ok(vec![catalog(), pet])]), |_| true).0, Err(error));
    }
    for (catalog, error) in [
        (answer("404 Not Found", b"{}"), EspErr::NOT_FOUND),
        (answer("503 Busy", b"{}"), EspErr::INVALID_RESPONSE),
        (answer("200 OK", b"{}"), EspErr::INVALID_RESPONSE),
        (answer("200 OK", &[b' '; 2000]), EspErr::INVALID_RESPONSE),
    ] {
        assert_eq!(run(&Script::new([Ok(vec![catalog])]), |_| true), (Err(error), vec![]));
    }
}
