//! The Games screen and the game runtime of the firmware, with the real drawing functions, screens and game
//! store. `tests/test_games.py` checks the games themselves.
use super::support::*;
use miniz_oxide::deflate::compress_to_vec_zlib;
use pm_board::{HOR_RES, VER_RES};
use pm_control::input_router::*;
use pm_hal::{EspErr, NvsValue, fake};
use pm_screens::screens::game_screen::*;
use pm_services::{
    buzzer::buzzer_sequence_playing,
    game_store::*,
    sleep_timer::{self, sleep_timer_init},
};
use pm_settings::{state::*, types::*};
use pm_ui::{
    GameDraw, Screen,
    slint::{Color, Model, ModelRc, Rgb8Pixel, platform::Key},
};
use sha2::{Digest, Sha256};

fn command(text: &str) {
    let argv = format!("game {text}");
    game_command(&argv.split(' ').collect::<Vec<_>>()).unwrap();
}
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn install(id: &str, source: &[u8]) {
    command(&format!("begin {id} {} {}", source.len(), hex(&Sha256::digest(source))));
    for (i, part) in source.chunks(64).enumerate() {
        command(&format!("chunk {} {}", i * 64, hex(part)));
    }
    command("commit");
}
fn shipped(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../../fs/games/{name}.lua", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
/// Callbacks that a script need not define itself.
const NOTHING: &str = "function init() end function update() return false end \
                       function event() return false end function draw() end\n";
fn script(id: &str, title: &str, code: &str) -> Vec<u8> {
    let header = format!("-- pubmote-game {{\"api\":1,\"id\":\"{id}\",\"title\":\"{title}\",\"version\":\"1\"}}\n");
    (header + NOTHING + code).into_bytes()
}

/// The Games screen with these games.
fn games(list: &[(&str, Vec<u8>)]) -> App {
    let app = App::with(|s| s.device.startup_sound = StartupSound::Beep);
    command("format ERASE_LITTLEFS");
    for (id, source) in list {
        install(id, source);
    }
    app.open(Screen::Extras);
    app.state().invoke_open_games();
    app.assert_screen(Screen::Games);
    app.operate("Loading games...").unwrap();
    app
}
fn launch(app: &App, index: i32) {
    app.state().invoke_games_launch(index);
    app.assert_screen(Screen::Game);
    app.operate("Loading game...").unwrap();
}
/// Starts a game with this code.
fn play(code: &str) -> App {
    let app = games(&[("probe", script("probe", "Probe", code))]);
    launch(&app, 0);
    app
}
fn error(app: &App) -> String {
    app.state().get_game_error().into()
}
fn drawn(app: &App) -> Vec<GameDraw> {
    rows(app.state().get_game_draw())
}
fn texts(app: &App) -> Vec<String> {
    drawn(app).into_iter().filter(|d| d.kind == 1).map(|d| d.text.into()).collect()
}
fn stored(key: &str) -> Option<NvsValue> {
    fake::nvs::dump().into_iter().find(|((_, k), _)| k == key).map(|(_, v)| v)
}

#[test]
fn shipping_packages_have_valid_metadata_and_size() {
    let _g = fake::start();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fs/games");
    let files = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path());
    let games: Vec<_> = files.filter(|path| path.extension().is_some_and(|e| e == "lua")).collect();
    assert!((3..=GAME_MAX_INSTALLED).contains(&games.len()));
    for path in games {
        let source = std::fs::read(&path).unwrap();
        assert!(source.len() <= GAME_MAX_BYTES);
        let info = game_store_metadata(&source).unwrap_or_else(|| panic!("{path:?}"));
        assert_eq!(info.id, path.file_stem().unwrap().to_str().unwrap());
    }
}

#[test]
fn the_catalog_is_sorted_by_title() {
    let _g = fake::start();
    let app = games(&[
        ("tetris", shipped("tetris")),
        ("aaa", script("aaa", "zebra", "")),
        ("whack", shipped("whack")),
        ("zzz", script("zzz", "Aardvark", "")),
    ]);
    let titles: Vec<String> = rows(app.state().get_installed_games()).into_iter().map(Into::into).collect();
    let mut sorted = titles.clone();
    sorted.sort();
    assert_eq!(titles, sorted); // By bytes, so capitals come first.
    assert_eq!((titles.len(), titles[0].as_str(), titles[3].as_str()), (4, "Aardvark", "zebra"));
    for index in [-1, 4] {
        app.state().invoke_games_launch(index);
        app.assert_screen(Screen::Games);
    }
    app.state().invoke_games_back();
    app.assert_screen(Screen::Extras);
}

#[test]
fn the_shipped_games_run_on_the_real_screen() {
    let _g = fake::start();
    let app = games(&["flappy", "tetris", "whack"].map(|name| (name, shipped(name))));
    for index in 0..3 {
        launch(&app, index);
        assert_eq!(error(&app), "");
        let first = app.ui.render();
        app.ui.key(Key::Return);
        for i in 0..200 {
            app.ui.advance_ms(33); // The timer of the screen ticks the game.
            if i % 7 == 0 {
                app.ui.key([Key::Return, Key::UpArrow, Key::DownArrow, Key::LeftArrow, Key::RightArrow][i % 5]);
            }
            assert_eq!(error(&app), "", "game {index}, tick {i}");
            assert_eq!(app.state().get_game_draw().row_count(), app.state().get_game_positions().row_count());
        }
        assert!(drawn(&app).len() > 3 && app.ui.render().differences(&first) > 1000);
        let score = work_count();
        assert_eq!(score, 0); // Nothing is written during a game.
        input_router_dispatch(InputAction::DoubleHold);
        app.ui.run_pending();
        if app.state().get_processing_message() == "Saving game score..." {
            app.operate("Saving game score...").unwrap();
        }
        app.assert_screen(Screen::Games);
        app.operate("Loading games...").unwrap();
    }
}

#[test]
fn a_canvas_is_shown_and_numbers_are_kept() {
    let _g = fake::start();
    let code = "local kept, color
         function init(best, value) kept, color = value, 0xff0000 game.canvas() end
         function event(kind) color = 0x00ff00 game.keep(kind) end
         function draw() game.fill(0, 0, 240, 240, color) game.show(0, 0, 100, 50) game.text(0, 60, 0, 'kept ' .. kept, 0, 10) end";
    let app = games(&[
        ("probe", script("probe", "a", code)),
        ("none", script("none", "b", "function draw() game.fill(0, 0, 9, 9, 0) end")),
        ("late", script("late", "c", "function draw() game.canvas() end")),
    ]);
    let middle = || app.ui.render().pixel(HOR_RES as usize / 2, VER_RES as usize / 4);
    let back = |save: bool| {
        app.state().invoke_game_back();
        app.ui.run_pending();
        if save {
            app.operate("Saving game score...").unwrap();
        }
        app.assert_screen(Screen::Games);
        app.operate("Loading games...").unwrap();
    };
    launch(&app, 0);
    assert_eq!((error(&app).as_str(), texts(&app)), ("", vec!["kept 0".to_string()]));
    let Rgb8Pixel { r, g, .. } = middle();
    assert!(r > 200 && g < 50);
    // Both pictures of the canvas.
    for _ in 0..3 {
        handle_game_event(5, 0.0, 0.0);
        let Rgb8Pixel { r, g, .. } = middle();
        assert!(r < 50 && g > 200);
    }
    assert_eq!(stored("probe_kp"), None);
    back(true);
    assert_eq!((stored("probe_kp"), stored("probe_hi")), (Some(NvsValue::U32(5)), None));
    launch(&app, 0);
    assert_eq!(texts(&app), ["kept 5"]);
    back(false);
    for (index, text) in [(1, "The game has no canvas"), (2, "Create the canvas in init")] {
        launch(&app, index);
        assert!(error(&app).ends_with(text), "{}", error(&app));
        back(false);
    }
}

/// Draws into the canvas and returns rows of 10 by 10 pixels: a letter for each color, `.` for none.
fn canvas(init: &str, draw: &str) -> Vec<String> {
    let app = play(&format!(
        "function init() game.canvas() {init} end
         function draw() game.fill(-5, -5, 999, 999, 0) {draw} game.show(0, 0, 100, 100) end"
    ));
    assert_eq!(error(&app), "");
    let image = app.state().get_game_draw().row_data(0).unwrap().image.to_rgb8().unwrap();
    let pixels = image.as_slice();
    let letter = |p: &Rgb8Pixel| match (p.r, p.g, p.b) {
        (0, 0, 0) => '.',
        (255, 0, 0) => 'r',
        (0, 255, 0) => 'g',
        (0, 0, 255) => 'b',
        _ => '?',
    };
    // Nothing is drawn across the edges.
    (0..10).map(|y| pixels[y * 240..][..10].iter().map(letter).collect()).collect()
}
#[test]
fn shapes_on_the_canvas() {
    let _g = fake::start();
    let rows = canvas(
        "",
        "game.fill(-3, 0, 5, 1.9, 0xff0000) game.fill(5, 0, -2, 5, 0xff0000) game.line(9, 0, 5, 2, 0x00ff00)
         game.triangle(0, 8, 0, 4, 4, 8, 0x0000ff) game.ellipse(7, 6, 2, 2, 0xff0000) game.ellipse(9, 9, 0, 0, 0x00ff00)
         game.ellipse(-4000, 1e30, 4000, 4000, 0xff0000) game.line(-4000, 9, 0, 9, 0x00ff00)",
    );
    let expected = [
        "rr.......g",
        ".......gg.",
        ".....gg...",
        "..........",
        "b.....rrr.",
        "bb...rrrrr",
        "bbb..rrrrr",
        "bbbb.rrrrr",
        "bbbbb.rrr.",
        "g........g",
    ];
    assert_eq!(rows, expected);
}
#[test]
fn pictures_on_the_canvas() {
    let _g = fake::start();
    // Red, green, then blue and a pixel with little opacity.
    let pixels = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 100]].concat();
    let texture = format!("game.texture(0, 2, 2, '{}')", encode(&pixels));
    let rows = canvas(
        &texture,
        "game.picture(0, 0, 0) game.picture(0, 3, 0, 2) game.picture(0, -1, 3, 1, 0x0000ff)
         game.picture(0, 0, 6, 3, nil, 1, 0, 1, 1) game.picture(0, 239, 239, 16)",
    );
    let expected = [
        "rg.rrgg...",
        "b..rrgg...",
        "...bb.....",
        "b..bb.....",
        "..........",
        "..........",
        "ggg.......",
        "ggg.......",
        "ggg.......",
        "..........",
    ];
    assert_eq!(rows, expected);
}
#[test]
fn wrong_arguments_of_the_canvas() {
    let _g = fake::start();
    let calls = [
        ("game.fill(0, 0, 9, 9, -1)", "out of range"),
        ("game.fill(0, 0, 9, 9, 0x1000000)", "out of range"),
        ("game.fill(0 / 0, 0, 9, 9, 0)", "invalid number"),
        ("game.line(1 / 0, 0, 9, 9, 0)", "invalid number"),
        ("game.ellipse(0, 0, -1, 1, 0)", "negative size"),
        ("game.picture(-1, 0, 0)", "no such texture"),
        ("game.picture(16, 0, 0)", "no such texture"),
        ("game.picture(3, 0, 0)", "no such texture"),
        ("game.picture(0, 0, 0, 17)", "out of range"),
        ("game.picture(0, 0, 0, 1, nil, 3)", "outside of the texture"),
        ("game.picture(0, 0, 0, 1, nil, 1, 0, 2, 1)", "outside of the texture"),
        ("game.picture(0, 0, 0, 1, nil, 0, -1)", "outside of the texture"),
        ("game.keep(-1)", "out of range"),
    ];
    let texture = encode(&[0; 16]);
    let code = calls.map(|(call, _)| format!("game.canvas() game.texture(0, 2, 2, '{texture}') {call}"));
    let results = messages("event", &code.each_ref().map(|call| call.as_str()));
    for ((call, expected), message) in calls.iter().zip(results) {
        assert!(message.contains(expected), "{call}: {message}");
    }
}

#[test]
fn callbacks_get_time_stick_and_events() {
    let _g = fake::start();
    let app = play(
        "local log = {}
         function add(s) log[#log + 1] = s if #log > 6 then table.remove(log, 1) end end
         function init(best) add('init ' .. best) end
         function update(dt, x, y, joystick) add(string.format('%.3f %.1f %.1f %s', dt, x, y, tostring(joystick))) end
         function event(kind, x, y) add(string.format('%d %.0f %.0f', kind, x, y)) end
         function draw() for i, s in ipairs(log) do game.text(0, i * 8, 0, s, 0xffffff, 10) end end",
    );
    assert_eq!(texts(&app), ["init 0"]);
    let joystick = app.state().get_joystick_supported();
    fake::time::advance_ms(33);
    handle_game_tick();
    assert_eq!(texts(&app)[1], format!("0.033 0.0 0.0 {joystick}"));
    // A long pause counts as one frame.
    fake::time::advance_ms(251);
    handle_game_tick();
    assert_eq!(texts(&app)[2], format!("0.033 0.0 0.0 {joystick}"));
    fake::time::advance_ms(250);
    handle_game_tick();
    assert_eq!(texts(&app)[3], format!("0.250 0.0 0.0 {joystick}"));

    app.ui.key(Key::Return);
    let (w, h) = (HOR_RES as f32, VER_RES as f32);
    app.ui.touch(&[(w / 2.0, h / 2.0), (w / 4.0, h / 2.0)]);
    let log: Vec<String> = texts(&app).into_iter().filter(|line| !line.contains('.')).collect();
    assert_eq!(log[log.len() - 4..], ["0 0 0", "5 50 50", "7 25 50", "6 25 50"]);
    for (action, line) in [
        (InputAction::StickUp, "1 0 0"),
        (InputAction::StickDown, "2 0 0"),
        (InputAction::StickLeft, "3 0 0"),
        (InputAction::StickRight, "4 0 0"),
    ] {
        assert!(input_router_dispatch(action));
        app.ui.run_pending();
        assert_eq!(texts(&app).last().unwrap(), line);
    }
    // A double press is two quick presses here, not "back".
    assert!(!input_router_dispatch(InputAction::DoublePress));
}

#[test]
fn the_stick_repeats_as_the_game_asks() {
    let _g = fake::start();
    let app = play(
        "local n = {0, 0, 0, 0}
         function init() game.repeat_input(200, 50) end
         function event(kind) n[kind] = n[kind] + 1 end
         function draw() game.text(0, 0, 0, table.concat(n, ' '), 0, 10) end",
    );
    let hold = |x: f32, y: f32, ms: u64| {
        for _ in 0..ms / 10 {
            input_router_poll_stick(x, y);
            fake::time::advance_ms(10);
        }
        input_router_poll_stick(0.0, 0.0);
        app.ui.run_pending();
        texts(&app)[0].clone()
    };
    assert_eq!(hold(1.0, 0.0, 400), "0 0 0 5"); // At 0, 200, 250, 300 and 350 ms.
}

#[test]
fn unchanged_frames_cost_nothing() {
    let _g = fake::start();
    let app = play(
        "local frames, go = 0, false
         function event() go = not go return false end
         function update() return go end
         function draw()
           frames = frames + 1
           game.rect(0, 0, 100, 100, 0x102030)
           game.column(10, 10, 80, 30, 2, 0, {{'fixed', 12, 0xffffff}, {'row', 10, 0xff0000, true}})
           game.text(10, 50, 0, 'frame ' .. frames, 0xffffff, 10)
         end",
    );
    assert_eq!(texts(&app), ["frame 1"]);
    handle_game_tick();
    assert_eq!(texts(&app), ["frame 1"]); // `false` means nothing to draw.
    let before = drawn(&app);
    handle_game_event(0, 0.0, 0.0);
    handle_game_tick();
    let after = drawn(&app);
    assert_eq!(texts(&app), ["frame 2"]);
    // The same label rows keep their model, so Slint does not lay them out again.
    assert!(before[1].labels == after[1].labels && before[1].labels.row_count() == 2);
    let place = |d: &GameDraw| (d.x, d.y, d.w, d.h, d.color);
    assert_eq!(place(&before[0]), place(&after[0]));
}

#[test]
fn drawing_is_limited_to_the_draw_callback_and_512_commands() {
    let _g = fake::start();
    let code = |count: i32| format!("function draw() for i = 1, {count} do game.rect(0, 0, 1, 1, 0) end end");
    let app = games(&[
        ("full", script("full", "a", &code(512))),
        ("over", script("over", "b", &code(513))),
        ("init", script("init", "c", "function init() game.rect(0, 0, 1, 1, 0) end")),
    ]);
    launch(&app, 0);
    assert_eq!((error(&app).as_str(), drawn(&app).len()), ("", 512));
    for (index, callback) in [(1, "draw"), (2, "init")] {
        app.open(Screen::Games);
        app.operate("Loading games...").unwrap();
        launch(&app, index);
        let error = error(&app);
        assert!(error.starts_with(&format!("Game stopped ({callback}): ")), "{error}");
        assert!(error.ends_with("Drawing budget exceeded"), "{error}");
    }
}

#[test]
fn a_failed_game_shows_why_and_exits() {
    let _g = fake::start();
    let app = games(&[
        ("aloop", script("aloop", "a", "function update() while true do end end")),
        ("bnone", script("bnone", "b", "draw = nil")),
        ("csyntax", script("csyntax", "c", "function (")),
        ("derror", script("derror", "d", &format!("error('{}')", "x".repeat(200)))),
        ("eindex", script("eindex", "e", "function event() local t = nil; return t.x end")),
        ("flib", script("flib", "f", "assert(io == nil and os == nil and require == nil and load == nil)")),
    ]);
    let run = |index: i32, act: &dyn Fn()| {
        launch(&app, index);
        act();
        let shown = error(&app);
        handle_game_tick(); // Nothing runs any more, and the text stays.
        assert_eq!(error(&app), shown);
        app.state().invoke_game_back();
        app.assert_screen(Screen::Games); // No score, so no waiting.
        app.operate("Loading games...").unwrap();
        shown
    };
    let runaway = run(0, &handle_game_tick);
    assert_eq!(runaway, "Game stopped (update): Game exceeded execution budget");
    assert_eq!(run(1, &|| {}), "Game is missing a required callback");
    let syntax = run(2, &|| {});
    assert!(syntax.starts_with("Game stopped (load): ") && syntax.contains(":3: "), "{syntax}");
    let long = run(3, &|| {});
    assert!(long.starts_with("Game stopped (startup): ") && long.ends_with("xxx"), "{long}");
    assert_eq!(long.len(), "Game stopped (startup): ".len() + 110);
    let index = run(4, &|| handle_game_event(0, 0.0, 0.0));
    assert!(index.starts_with("Game stopped (event): ") && index.contains("attempt to index a nil value"), "{index}");
    assert_eq!(run(5, &|| {}), "");
}

#[test]
fn the_best_score_is_saved_on_exit_only_if_it_grew() {
    let _g = fake::start();
    let code = "local best
         function init(value) best = value end
         function event(kind) game.save_score(kind * 100) end
         function draw() game.text(0, 0, 0, 'best ' .. best, 0, 10) end";
    let long = "a_very_long_identifier";
    let app = games(&[("probe", script("probe", "a", code)), (long, script(long, "b", code))]);
    let exit = || {
        app.state().invoke_game_back();
        app.ui.run_pending();
        let saves = app.state().get_processing_message() == "Saving game score...";
        if saves {
            app.operate("Saving game score...").unwrap();
        }
        app.assert_screen(Screen::Games);
        app.operate("Loading games...").unwrap();
        saves
    };
    launch(&app, 0);
    assert!(!exit()); // No score, no write.
    launch(&app, 0);
    handle_game_event(5, 0.0, 0.0);
    handle_game_event(3, 0.0, 0.0); // Lower
    assert_eq!(stored("probe_hi"), None);
    assert!(exit());
    assert_eq!(stored("probe_hi"), Some(NvsValue::U32(500)));
    launch(&app, 0);
    assert_eq!(texts(&app), ["best 500"]);
    handle_game_event(4, 0.0, 0.0);
    assert!(exit());
    assert_eq!(stored("probe_hi"), Some(NvsValue::U32(500)));

    // Long names do not share a key.
    launch(&app, 1);
    assert_eq!(texts(&app), ["best 0"]);
    handle_game_event(7, 0.0, 0.0);
    // A failed save keeps the game on the screen, and the next exit tries again.
    fake::nvs::fail_writes(Some(EspErr::FAIL));
    app.state().invoke_game_back();
    assert!(app.operate("Saving game score...").is_err());
    app.assert_screen(Screen::Game);
    app.state().set_operation_error("".into());
    fake::nvs::fail_writes(None);
    assert!(exit());
    assert_eq!(stored(&game_score_key(long)), Some(NvsValue::U32(700)));
}

/// `base64` of zlib data, as `scripts/pack_game_assets.py` writes it.
fn encode(pixels: &[u8]) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let data = compress_to_vec_zlib(pixels, 9);
    let mut text = String::new();
    for part in data.chunks(3) {
        let bits = part.iter().chain(&[0, 0]).take(3).fold(0u32, |bits, b| bits << 8 | u32::from(*b));
        for i in 0..4 {
            let digit = DIGITS[(bits >> (18 - 6 * i) & 63) as usize];
            text.push(if i <= part.len() { digit.into() } else { '=' });
        }
    }
    text
}

#[test]
fn textures_are_decoded_drawn_and_limited() {
    let _g = fake::start();
    let (red, clear) = ([255, 0, 0, 255], [0, 0, 0, 0]);
    let two = encode(&[red, clear].concat());
    let app = play(&format!(
        "function init() game.texture(3, 2, 1, '{two}') end
         function draw()
           game.rect(0, 0, 100, 100, 0x0000ff)
           game.sprite(3, 30, 30, 40, 40)
           game.sprite(3, 30, 70, 40, 10, 0x00ff00)
         end"
    ));
    assert_eq!(error(&app), "");
    app.ui.advance_ms(1000); // The slide to the game ends.
    let frame = app.ui.render();
    let at = |x: usize, y: usize| frame.pixel(x * HOR_RES as usize / 100, y * VER_RES as usize / 100);
    let rgb = |r, g, b| Rgb8Pixel { r, g, b };
    assert_eq!((at(35, 50), at(65, 50)), (rgb(255, 0, 0), rgb(0, 0, 255)));
    assert_eq!((at(35, 75), at(65, 75)), (rgb(0, 255, 0), rgb(0, 0, 255)));

    drop(app);
    let big = encode(&[0; 256 * 256 * 4]);
    let wrong_size = encode(&[0; 12]);
    let calls = [
        (format!("game.texture(0, 2, 1, '{wrong_size}')"), "invalid texture data"),
        ("game.texture(0, 2, 1, 'AAAA')".into(), "invalid texture data"),
        ("game.texture(0, 2, 1, '!!!!')".into(), "invalid texture encoding"),
        ("game.texture(0, 2, 1, 'AAA')".into(), "texture budget exceeded"),
        ("game.texture(16, 2, 1, '')".into(), "out of range"),
        ("game.texture(0, 257, 1, '')".into(), "out of range"),
        (format!("game.texture(0, 256, 256, '{big}') game.texture(1, 2, 1, '{two}')"), "texture budget exceeded"),
    ];
    let results = messages("event", &calls.each_ref().map(|(call, _)| call.as_str()));
    for ((call, expected), message) in calls.iter().zip(results) {
        assert!(message.contains(expected), "{}: {message}", &call[..call.len().min(80)]);
    }
    // Not while drawing.
    let message = &messages("draw", &[&format!("game.texture(0, 2, 1, '{two}')")])[0];
    assert!(message.contains("texture budget exceeded"), "{message}");
}
/// Runs each call in this callback, `draw` or `event`, and gives the errors. The game starts anew each time.
fn messages(callback: &str, calls: &[&str]) -> Vec<String> {
    let mut code = String::from("local calls = {}\n");
    for (i, call) in calls.iter().enumerate() {
        code += &format!("calls[{i}] = function() {call} end\n");
    }
    code += match callback {
        "draw" => "local call function event(k) call = calls[k] end function draw() if call then call() end end",
        _ => "function event(k) calls[k]() end",
    };
    let app = play(&code);
    let mut found = vec![];
    for (i, call) in calls.iter().enumerate() {
        handle_game_event(i as i32, 0.0, 0.0);
        let error = error(&app);
        assert!(error.starts_with(&format!("Game stopped ({callback}): ")), "{call}: {error}");
        found.push(error);
        teardown_game_properties();
        setup_game_properties();
        app.operate("Loading game...").unwrap();
    }
    found
}

#[test]
fn wrong_arguments_are_errors_of_the_script() {
    let _g = fake::start();
    let calls = [
        ("game.rect(0/0, 0, 1, 1, 0)", "invalid coordinate"),
        ("game.rect(301, 0, 1, 1, 0)", "invalid coordinate"),
        ("game.rect(0, 0, -1, 1, 0)", "negative size"),
        ("game.rect(0, 0, 1, 1, 0x1000000)", "out of range"),
        ("game.rect(0, 0, 1, 1, 0, 0, 0, 0, 256)", "out of range"),
        ("game.text(0, 0, 0, string.rep('x', 97), 0, 10)", "text too long"),
        ("game.text(0, 0, 0, 'a\\0b', 0, 10)", "text too long"),
        ("game.text(0, 0, 0, 'a', 0, 7)", "out of range"),
        ("game.column(0, 0, 1, 1, 0, 0, {1})", "table expected"),
        ("local t = {} for i = 1, 17 do t[i] = {'a', 10, 0} end game.column(0, 0, 1, 1, 0, 0, t)", "too many labels"),
        ("game.column(0, 0, 1, 1, 0, 0, {{string.rep('x', 97), 10, 0}})", "label too long"),
        ("game.random(0)", "out of range"),
        ("game.save_score(1000000001)", "out of range"),
        ("game.repeat_input(0, 29)", "repeat interval too short"),
        ("game.haptic(6)", "out of range"),
        ("game.tone(4001, 10)", "out of range"),
        ("game.sequence({})", "invalid sequence length"),
        ("game.sequence({{440, 0}})", "out of range"),
        ("game.sprite(16, 0, 0, 1, 1)", "out of range"),
    ];
    let results = messages("draw", &calls.map(|(call, _)| call));
    for ((call, expected), message) in calls.iter().zip(results) {
        assert!(message.contains(expected), "{call}: {message}");
    }
}

#[test]
fn sound_follows_the_setting_and_ends_with_the_game() {
    let _g = fake::start();
    let code = "function event(kind)
           if kind == 1 then game.sequence({{440, 500}, {0, 500}}, true) end
           if kind == 2 then game.sequence({{440, 1}, {9999, 1}}) end
         end";
    let app = play(code);
    handle_game_event(1, 0.0, 0.0);
    assert_eq!(buzzer_sequence_playing(), pm_board::BUZZER_ENABLED); // Not every board has one.
    app.state().invoke_game_back();
    app.assert_screen(Screen::Games);
    assert!(!buzzer_sequence_playing());
    app.operate("Loading games...").unwrap();

    launch(&app, 0);
    handle_game_event(1, 0.0, 0.0);
    handle_game_event(2, 0.0, 0.0); // A wrong note stops everything.
    assert!(!buzzer_sequence_playing() && error(&app).contains("out of range"));
    settings_set_startup_sound(StartupSound::Disabled);
    app.open(Screen::Games);
    app.operate("Loading games...").unwrap();
    launch(&app, 0);
    handle_game_event(1, 0.0, 0.0);
    assert!(!buzzer_sequence_playing() && error(&app).is_empty());
}

#[test]
fn commands_carry_every_style() {
    let _g = fake::start();
    let app = play(
        "function draw()
           game.rect(1, 2, 3, 4, 0x112233, 5, 6, 0x445566, 128)
           game.text(1, 2, 3, 'hi', 0x112233, 14, 9, true, true)
           game.column(1, 2, 3, 4, 5, 6, {
             {'one', 12, 0xabcdef, true, true, 7, {1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2}, 1.5, true},
             {7, 10, 0}})
           game.exit(40, 90, 20, 8)
           local w, h, square, joystick, button = game.screen()
           game.text(0, 0, 0, string.format('%d %d %s %s %s', w, h, tostring(square), tostring(joystick),
                                            tostring(button)), 0, 10)
         end",
    );
    assert_eq!(error(&app), "");
    let list = drawn(&app);
    let color = Color::from_argb_u8;
    assert_eq!((list[0].radius, list[0].border), (5.0, 6.0));
    assert_eq!((list[0].color, list[0].edge), (color(128, 0x11, 0x22, 0x33), color(255, 0x44, 0x55, 0x66)));
    assert_eq!(
        (list[1].text.as_str(), list[1].font, list[1].h, list[1].mono, list[1].bold),
        ("hi", 14, 9.0, true, true)
    );
    assert_eq!((list[2].spacing, list[2].pad_bottom), (5.0, 6.0));
    let labels = rows(list[2].labels.clone());
    let one = &labels[0];
    assert_eq!((one.text.as_str(), one.font, one.height, one.cell, one.wrap), ("one", 12, 7.0, 1.5, true));
    let cells = rows::<Color>(ModelRc::clone(&one.cells));
    assert_eq!((cells.len(), cells[0], cells[1]), (16, color(255, 0, 0, 1), color(0, 0, 0, 0)));
    assert_eq!((labels[1].text.as_str(), labels[1].height, labels[1].cells.row_count()), ("7", -1.0, 0));
    assert_eq!((list[3].kind, list[3].x, list[3].w), (4, 40.0, 20.0));
    let state = app.state();
    let expected = format!(
        "{HOR_RES} {VER_RES} {} {} {}",
        pm_board::UI_SHAPE == 1,
        state.get_joystick_supported(),
        state.get_button_supported()
    );
    assert_eq!(texts(&app)[1], expected);

    // The firmware's own Exit button works by touch.
    app.ui.advance_ms(1000);
    app.ui.tap(HOR_RES as f32 / 2.0, VER_RES as f32 * 0.94);
    app.ui.advance_ms(300);
    app.assert_screen(Screen::Games);
}

#[test]
fn a_game_rests_behind_the_overlay_and_after_the_exit() {
    let _g = fake::start();
    let app = play(
        "local n = 0
         function update() n = n + 1 end function event() n = n + 100 end
         function draw() game.text(0, 0, 0, tostring(n), 0, 10) end",
    );
    handle_game_tick();
    assert_eq!(texts(&app), ["1"]);
    sleep_timer_init(|| {});
    sleep_timer::fake::AUTO_OFF_MS.set(Some(60_000));
    assert!(pm_screens::ui_operation::ui_processing_begin("Busy"));
    handle_game_tick();
    fake::time::advance_ms(5);
    let before = sleep_timer::fake::deadline_us();
    handle_game_event(0, 0.0, 0.0);
    assert!(sleep_timer::fake::deadline_us() != before); // Any input keeps the remote awake.
    sleep_timer::fake::AUTO_OFF_MS.set(None);
    assert_eq!(texts(&app), ["1"]);
    pm_screens::ui_operation::ui_processing_end(None);
    app.ui.advance_ms(500);
    app.state().invoke_game_back();
    app.assert_screen(Screen::Games);
    let last = texts(&app);
    handle_game_tick();
    handle_game_event(0, 0.0, 0.0);
    assert_eq!(texts(&app), last); // The picture stays for the exit animation.
}
