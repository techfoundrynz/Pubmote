//! The store of the installed games, and the upload protocol of `scripts/install_game.py`.
use pm_hal::fake::{self, flash};
use pm_storage::{fs, game_store::*};
use sha2::{Digest, Sha256};

const LITTLEFS: u32 = 0xDF_0000;
const INVALID: &str = "Invalid command or unformatted LittleFS";

fn game(command: &str) -> Result<(), &'static str> {
    let command = format!("game {command}");
    game_command(&command.split(' ').collect::<Vec<_>>())
}
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn begin(id: &str, data: &[u8]) -> Result<(), &'static str> {
    game(&format!("begin {id} {} {}", data.len(), hex(&Sha256::digest(data))))
}
fn send(data: &[u8]) -> Result<(), &'static str> {
    data.chunks(64).enumerate().try_for_each(|(i, part)| game(&format!("chunk {} {}", i * 64, hex(part))))
}
fn install(id: &str, data: &[u8]) -> Result<(), &'static str> {
    begin(id, data)?;
    send(data)?;
    game("commit")
}
fn source(id: &str, version: &str, size: usize) -> Vec<u8> {
    let mut source = format!(
        "-- pubmote-game {{\"api\":1,\"id\":\"{id}\",\"title\":\"Title of {id}\",\"version\":\"{version}\"}}\n"
    )
    .into_bytes();
    source.resize(size, b'x');
    source
}
fn start() -> impl Drop {
    let guard = fake::start();
    game("format ERASE_LITTLEFS").unwrap();
    guard
}
fn versions() -> Vec<(String, String)> {
    game_store_list(GAME_MAX_INSTALLED).into_iter().map(|g| (g.id, g.version)).collect()
}
/// Forgets what is in RAM and keeps the flash.
fn reboot() {
    flash::fail_after(None);
    flash::load(LITTLEFS, &flash::content(LITTLEFS, 0x20_0000));
}
fn staged() -> bool {
    fs::stat("/games/.upload").is_ok()
}

#[test]
fn shipping_packages_have_valid_metadata_and_size() {
    let _g = start();
    let mut names = Vec::new();
    for entry in std::fs::read_dir("../../../fs/games").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "lua") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let source = std::fs::read(&path).unwrap();
        assert!((1..=GAME_MAX_BYTES).contains(&source.len()) && !source.contains(&0));
        assert_eq!(game_store_metadata(&source).unwrap().id, name);
        install(&name, &source).unwrap();
        assert!(game_store_read(&name).unwrap() == source);
        names.push(name);
    }
    names.sort();
    assert_eq!(names, ["flappy", "tetris", "whack"]);
    reboot();
    let list = game_store_list(GAME_MAX_INSTALLED);
    assert_eq!(list.iter().map(|g| g.id.clone()).collect::<Vec<_>>(), names);
    assert_eq!(list[0].title, "Flappy Penguin");
    assert_eq!(game_store_list(2).len(), 2);
}

/// `games.img` has the used blocks of `install_game.py --build-fs games.img flappy.lua tetris.lua`, each behind
/// its number (u32).
#[test]
fn reads_an_image_of_install_game() {
    let _g = fake::start();
    for block in std::fs::read("../../tests/golden/littlefs/games.img").unwrap().chunks_exact(4 + 4096) {
        let number = u32::from_le_bytes(block[..4].try_into().unwrap());
        flash::load(LITTLEFS + number * 4096, &block[4..]);
    }
    assert_eq!(versions(), [("flappy".into(), "1.0.0".into()), ("tetris".into(), "1.0.0".into())]);
    assert_eq!(game_store_read("flappy").unwrap().len(), 4590);
    assert_eq!(game_store_read("tetris").unwrap().len(), 10_600);
    install("third", &source("third", "2", 5000)).unwrap();
    reboot();
    assert_eq!(versions().len(), 3);
    assert_eq!(game_store_read("tetris").unwrap().len(), 10_600);
}

#[test]
fn metadata_rules() {
    let with = |json: &str| game_store_metadata(format!("-- pubmote-game {json}\nrest").as_bytes());
    let full = |id: &str, title: &str, version: &str| {
        with(&format!(r#"{{"api":1,"id":"{id}","title":"{title}","version":"{version}"}}"#)).is_some()
    };
    assert!(full("a_b-9", "T", "1"));
    assert!(full(&"a".repeat(23), &"t".repeat(47), &"v".repeat(23)));
    assert!(!full(&"a".repeat(24), "T", "1") && !full("", "T", "1") && !full("A", "T", "1") && !full("a.b", "T", "1"));
    assert!(!full("a", &"t".repeat(48), "1") && !full("a", "", "1"));
    assert!(!full("a", "T", &"v".repeat(24)) && !full("a", "T", ""));
    // Bytes count, not characters.
    assert!(full("a", &"\u{e9}".repeat(23), "1") && !full("a", &"\u{e9}".repeat(24), "1"));
    let body = r#""id":"a","title":"T","version":"1""#;
    assert!(with(&format!("{{\"api\":1.0,{body}}}\r")).is_some());
    for bad in [
        format!("{{\"api\":2,{body}}}"),
        format!("{{\"api\":\"1\",{body}}}"),
        format!("{{{body}}}"),
        format!("{{\"api\":1,{body}}} x"),
        format!("{{\"api\":1,{body}"),
        r#"{"api":1,"id":5,"title":"T","version":"1"}"#.into(),
        String::new(),
    ] {
        assert_eq!(with(&bad), None, "{bad}");
    }
    let line = |size: usize| {
        let json = format!("-- pubmote-game {{\"api\":1,{body}}}");
        format!("{json}{}\n", " ".repeat(size - json.len() - 1)).into_bytes()
    };
    assert!(game_store_metadata(&line(256)).is_some());
    assert!(game_store_metadata(&line(257)).is_none());
    assert_eq!(game_store_metadata(b""), None);
    assert_eq!(game_store_metadata(b"-- pubmote-game"), None);
    assert_eq!(game_store_metadata(&source("a", "1", 100)[..60]), None);
}

#[test]
fn an_unformatted_partition_is_never_formatted_by_itself() {
    let _g = fake::start();
    assert!(!game_store_mount());
    assert_eq!(game_store_list(12), []);
    assert_eq!(game_store_read("a"), None);
    let data = source("a", "1", 200);
    assert_eq!(begin("a", &data), Err(INVALID));
    assert_eq!(game("abort"), Err(INVALID));
    assert_eq!(game("format"), Err(INVALID));
    assert_eq!(game("format erase_littlefs"), Err(INVALID));
    assert!(flash::content(LITTLEFS, 0x20_0000).iter().all(|b| *b == 0xff));
    game("format ERASE_LITTLEFS").unwrap();
    install("a", &data).unwrap();
    game("format ERASE_LITTLEFS").unwrap();
    assert_eq!(game_store_list(12), []);
    install("a", &data).unwrap();
}

#[test]
fn upload_rules() {
    let _g = start();
    let data = source("game", "1", 1000);
    let hash = hex(&Sha256::digest(&data));
    for bad in [
        "begin".into(),
        format!("begin game 1000 {hash} x"),
        format!("begin Game 1000 {hash}"),
        format!("begin game 0 {hash}"),
        format!("begin game 262145 {hash}"),
        format!("begin game -1 {hash}"),
        format!("begin game 99999999999 {hash}"),
        format!("begin game 10x {hash}"),
        format!("begin game + {hash}"),
        format!("begin game 1000 {}", &hash[1..]),
        format!("begin game 1000 {}", hash.to_uppercase()),
        "chunk 0 00".into(),
        "commit".into(),
        "remove".into(),
        "remove game".into(),
        "remove ../x".into(),
        "unknown".into(),
        "".into(),
    ] {
        assert_eq!(game(&bad), Err(INVALID), "{bad}");
        assert!(!staged(), "{bad}");
    }
    // Every wrong chunk ends the upload.
    for bad in ["64 00", "0 0", "0 0g", "0 AB", "x 00", " 00", &format!("0 {}", "00".repeat(257))] {
        begin("game", &data).unwrap();
        assert!(staged());
        assert_eq!(game(&format!("chunk {bad}")), Err(INVALID), "{bad}");
        assert!(!staged());
        assert_eq!(game(&format!("chunk 0 {}", hex(&data[..64]))), Err(INVALID));
    }
    // Beyond the announced size.
    begin("game", &data[..100]).unwrap();
    assert_eq!(game(&format!("chunk 0 {}", "00".repeat(101))), Err(INVALID));
    // 256 bytes at once are allowed. An early commit fails, and the upload goes on.
    begin("game", &data).unwrap();
    for (i, part) in data.chunks(256).enumerate() {
        assert_eq!(game("commit"), Err(INVALID));
        game(&format!("chunk {} {}", i * 256, hex(part))).unwrap();
    }
    game("commit").unwrap();
    assert!(!staged() && game_store_read("game").unwrap() == data);
    assert_eq!(game("commit"), Err(INVALID));
    game("remove game").unwrap();
    assert_eq!(game_store_list(12), []);
    assert_eq!(game("remove game"), Err(INVALID));
}

#[test]
fn a_failed_update_keeps_the_installed_game() {
    let _g = start();
    let (old, new) = (source("game", "1", 3000), source("game", "2", 5000));
    install("game", &old).unwrap();
    let unchanged = || {
        assert!(!staged());
        assert_eq!(versions(), [("game".into(), "1".into())]);
        assert!(game_store_read("game").unwrap() == old);
    };
    begin("game", &new).unwrap();
    send(&new[..640]).unwrap();
    game("abort").unwrap();
    unchanged();
    // A wrong hash.
    game(&format!("begin game {} {}", new.len(), "0".repeat(64))).unwrap();
    send(&new).unwrap();
    assert_eq!(game("commit"), Err(INVALID));
    unchanged();
    // The id in the file is not the one of the upload, or there is no metadata.
    assert_eq!(install("game", &source("other", "2", 500)), Err(INVALID));
    unchanged();
    assert_eq!(install("game", &[b'x'; 500]), Err(INVALID));
    unchanged();
    // A new upload replaces an unfinished one, also if it is refused.
    begin("game", &new).unwrap();
    assert_eq!(game("begin game 0 0"), Err(INVALID));
    unchanged();
    install("game", &new).unwrap();
    assert_eq!(versions(), [("game".into(), "2".into())]);
}

#[test]
fn a_full_partition_and_flash_errors() {
    let _g = start();
    let size = GAME_MAX_BYTES / 2;
    let data = source("game", "1", size);
    let mut installed = 0;
    let error = loop {
        let id = format!("game{installed}");
        match install(&id, &source(&id, "1", size)) {
            Ok(()) => installed += 1,
            Err(e) => break e,
        }
    };
    assert_eq!((installed, error), (15, "Not enough filesystem space"));
    assert_eq!(game_store_list(GAME_MAX_INSTALLED).len(), 12);
    game("remove game0").unwrap();
    begin("game", &data).unwrap();
    flash::fail_after(Some(3));
    assert_eq!(send(&data), Err(INVALID));
    flash::fail_after(None);
    reboot();
    assert_eq!(game_store_list(20).len(), 14);
    install("game", &data).unwrap();
}

/// The power fails at every flash operation of an update.
#[test]
fn power_loss_leaves_the_old_or_the_new_game() {
    let _g = start();
    let (old, new) = (source("game", "1", 3000), source("game", "2", 5000));
    let other = source("other", "1", 700);
    install("other", &other).unwrap();
    install("game", &old).unwrap();
    let before = flash::content(LITTLEFS, 0x20_0000);
    for ops in 0.. {
        flash::fail_after(None);
        flash::load(LITTLEFS, &before);
        assert!(game_store_mount());
        flash::fail_after(Some(ops));
        let result = install("game", &new);
        reboot();
        assert!(game_store_mount());
        let is_new = game_store_read("game").unwrap() == new;
        assert!(is_new || result.is_err() && game_store_read("game").unwrap() == old, "after {ops} operations");
        assert!(game_store_read("other").unwrap() == other);
        assert_eq!(versions().len(), 2);
        // The next upload works, whatever is left of this one.
        if result.is_err() {
            install("game", &new).unwrap();
            continue;
        }
        assert!(ops > 10, "{ops}");
        break;
    }
}
