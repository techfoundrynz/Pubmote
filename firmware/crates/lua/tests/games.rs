//! The games in `fs/games` on the Lua runtime of the firmware, with the checks of `tests/test_games.py`.
//! The state checks are Lua functions behind the game's own code.
mod common;
use common::*;

const CHECKS: &str = r#"
local function eq(a, b, what)
    if a ~= b then error((what or 'value') .. ': ' .. tostring(a) .. ' instead of ' .. tostring(b)) end
end
local function near(a, b) if math.abs(a - b) > 1e-5 then eq(a, b) end end
"#;

#[test]
fn packages_run_and_render_with_bounded_memory() {
    let _g = pm_hal::fake::start();
    for name in ["flappy", "garage", "tetris", "whack"] {
        let mut game = Game::new(name, "");
        game.draw();
        game.event(0);
        let mut most = 0;
        for i in 0..1500 {
            if i % 7 == 0 {
                game.event(i % 5);
            }
            game.update(0.033, (i as f32 / 30.0).sin(), true);
            let drawn = game.draw();
            assert!((1..=512).contains(&drawn), "{name}: {drawn} commands");
            most = most.max(game.0.memory());
        }
        println!("{name}: {} KB of 256 KB at most", most / 1024);
        assert!(most < 256 * 1024);
    }
}

#[test]
fn flappy_ground_collision_saves_score_and_can_restart() {
    let _g = pm_hal::fake::start();
    let extra = format!(
        "{CHECKS}
        function dead() eq(inspect().state, 2) end
        function again() eq(inspect().state, 1) end
        function flap() eq(inspect().v, -76) end"
    );
    let mut game = Game::new("flappy", &extra);
    game.event(0);
    for _ in 0..100 {
        game.update(0.033, 0.0, false);
    }
    game.call("dead", &[]);
    // No NVS write unless the score improves.
    assert!(SAVED.with_borrow(|s| s.is_empty()));
    game.event(0);
    game.call("again", &[]);
    game.event(0);
    game.call("flap", &[]);
}

#[test]
fn flappy_pass_and_difficulty() {
    let _g = pm_hal::fake::start();
    // The tolerance is larger than in the Python test: the firmware has 32-bit numbers.
    let extra = format!(
        "{CHECKS}
        function place() local s = inspect(); s.pillars[1].x = 16; s.pillars[1].y = s.y end
        function check() local s = inspect(); eq(s.score, 1); near(s.gap, 25.9); near(s.speed, 32.3) end"
    );
    let mut game = Game::new("flappy", &extra);
    game.event(0);
    game.call("place", &[]);
    game.update(0.001, 0.0, false);
    game.call("check", &[]);
}

#[test]
fn tetris_clear_scoring_and_collapse() {
    let _g = pm_hal::fake::start();
    // Vertical I fills the final column in the bottom four rows.
    let extra = format!(
        "{CHECKS}
        function place()
            local s = inspect()
            for y = 16, 19 do for x = 0, 8 do s.board[y * 10 + x + 1] = 2 end end
            s.piece, s.rot, s.x, s.y = 1, 1, 7, 16
        end
        function cleared()
            local s = inspect(); eq(s.lines, 4, 'lines'); eq(s.score, 800, 'score'); eq(s.flash, 130, 'flash')
        end
        function empty() for i = 1, 200 do eq(inspect().board[i], 0, i) end end"
    );
    let mut game = Game::new("tetris", &extra);
    game.event(0);
    game.call("place", &[]);
    game.event_at(5, 50.0, 40.0);
    game.event_at(7, 50.0, 60.0);
    game.event_at(6, 50.0, 60.0);
    game.call("cleared", &[]);
    game.update(0.1, 0.0, false);
    game.update(0.1, 0.0, false);
    game.call("empty", &[]);
}

#[test]
fn tetris_hold_once_per_piece() {
    let _g = pm_hal::fake::start();
    let extra = format!(
        "{CHECKS}
        local first, current
        function before() first = inspect().piece end
        function held() eq(inspect().hold, first); current = inspect().piece end
        function same() eq(inspect().piece, current); eq(inspect().hold, first) end"
    );
    let mut game = Game::new("tetris", &extra);
    game.event(0);
    game.call("before", &[]);
    for check in ["held", "same"] {
        game.event_at(5, 50.0, 50.0);
        game.event_at(7, 50.0, 30.0);
        game.event_at(6, 50.0, 30.0);
        game.call(check, &[]);
    }
}

#[test]
fn whack_golden_combo_croissant_and_wine() {
    let _g = pm_hal::fake::start();
    let extra = format!(
        "{CHECKS}
        function all()
            local s = inspect()
            local function hit(kind)
                local h = s.holes[s.target]
                h.phase, h.kind, h.pop = 2, kind, 1
                event(0, 0, 0)
            end
            for _ = 1, 5 do hit(0) end
            eq(s.score, 6, 'fifth hit starts x2')
            hit(1)
            eq(s.score, 16)
            hit(2)
            eq(s.lives, 2)
            eq(s.combo, 0)
            hit(4)
            eq(s.lives, 5)
        end"
    );
    let mut game = Game::new("whack", &extra);
    game.event(0);
    game.call("all", &[]);
}

#[test]
fn whack_escape_game_over_guard_and_stick_target() {
    let _g = pm_hal::fake::start();
    let extra = format!(
        "{CHECKS}
        function target() eq(inspect().target, 1) end
        function last()
            local s = inspect(); s.lives = 1
            local h = s.holes[1]; h.kind, h.phase, h.pop = 0, 3, .01
        end
        function over() eq(inspect().state, 2) end
        function playing() eq(inspect().state, 1) end"
    );
    let mut game = Game::new("whack", &extra);
    game.event(0);
    game.update(0.033, 1.0, true);
    game.call("target", &[]);
    game.call("last", &[]);
    game.update(0.033, 0.0, false);
    game.call("over", &[]);
    game.event(0);
    game.call("over", &[]);
    for _ in 0..25 {
        game.update(0.033, 0.0, false);
    }
    game.event(0);
    game.call("playing", &[]);
}

// `tests/test_games.py` checks all rules of Garage Rider. These two depend on the numbers of the firmware.
#[test]
fn garage_jump_height_and_time() {
    let _g = pm_hal::fake::start();
    let extra = format!(
        "{CHECKS}
        local ticks, top = 0, 74
        function falling() ticks = ticks + 1; top = math.min(top, inspect().y); return not inspect().grounded end
        function check()
            eq(inspect().y, 74)
            if ticks < 84 or ticks > 98 then eq(ticks, 'about 91', 'ticks of 1/120 s') end
            if 74 - top < 21 or 74 - top > 23 then eq(74 - top, 'about 22', 'height') end
        end"
    );
    let mut game = Game::new("garage", &extra);
    game.event(0);
    game.event(2);
    game.event(0);
    let tick = 1.0001 / 120.0;
    game.update(tick, 0.0, false);
    while game.call("falling", &[]) {
        game.update(tick, 0.0, false);
    }
    game.call("check", &[]);
}

#[test]
fn garage_trails_can_be_ridden_also_at_full_speed() {
    let _g = pm_hal::fake::start();
    // A simple rider that brakes and jumps, without drones and power-ups.
    let extra = format!(
        "{CHECKS}
        function late() inspect().ride_seconds = 120 end
        function clear() for _, o in ipairs(inspect().objects) do if o.kind == 3 or o.kind >= 6 then o.active = false end end end
        function steer()
            local s, jump = inspect(), false
            s.direction = s.vx > 38 and 0 or 1
            for _, o in ipairs(s.objects) do
                if o.kind == 1 and o.x > s.x and o.x - s.x < 15 and o.y < s.y and o.y + o.h > s.y - 14
                    or o.kind == 0 and o.y == s.y and s.x >= o.x and o.x + o.w > s.x and o.x + o.w - s.x < 6 then jump = true end
            end
            if s.grounded and jump then event(0, 0, 0) end
            return s.state == 1
        end
        local trail = 0
        function cleared()
            trail = trail + 1
            local s = inspect()
            eq(s.state, trail == 3 and 4 or 3, 'state'); eq(s.stage_crashes, 0, 'falls'); eq(s.checkpoint, true, 'flag')
        end
        function next_lap() local s = inspect(); eq(s.state, 1); eq(s.level, 0); eq(s.lap, 1); eq(s.lives, 3) end"
    );
    for late in [false, true] {
        let mut game = Game::new("garage", &extra);
        game.event(0);
        if late {
            game.call("late", &[]);
        }
        for _ in 0..3 {
            game.call("clear", &[]);
            for _ in 0..6000 {
                if !game.call("steer", &[]) {
                    break;
                }
                game.update(1.0 / 60.0, 0.0, false);
            }
            game.call("cleared", &[]);
            game.event(0);
        }
        game.call("next_lap", &[]);
        assert!(SAVED.with_borrow(|s| s.last().is_some_and(|score| *score >= 300)));
    }
}

#[test]
fn idle_and_ignored_events_do_not_request_redraw() {
    let _g = pm_hal::fake::start();
    for name in ["flappy", "garage", "whack", "tetris"] {
        let mut game = Game::new(name, "");
        assert!(!game.update(0.033, 0.0, true), "{name}");
        assert!(!game.event(7), "{name}");
        game.event(0);
        assert!(game.update(0.033, 0.0, true), "{name}");
    }
}

#[test]
fn whack_supports_firmware_requiring_omitted_sprite_tint() {
    let _g = pm_hal::fake::start();
    let mut game = Game::new("whack", "");
    game.draw();
    game.event(0);
    for _ in 0..120 {
        game.update(0.033, 0.0, true);
        game.draw();
    }
    SPRITES.with_borrow(|s| {
        assert!(!s.is_empty());
        assert!(s.iter().all(|(_, tint_ok)| *tint_ok), "sprite tint must be omitted or numeric");
    });
}

#[test]
fn runaway_callback_is_stopped() {
    let _g = pm_hal::fake::start();
    let source = "-- pubmote-game {\"api\":1}\nfunction init() while true do end end";
    let error = Game::from_source(source, 0).err().unwrap();
    assert!(error.ends_with("Game exceeded execution budget"), "{error}");
}
