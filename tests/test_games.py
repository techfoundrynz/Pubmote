"""Run the actual installable Lua packages with a deterministic host API."""
import math
from pathlib import Path
import unittest
import tempfile


ROOT = Path(__file__).resolve().parents[1]


import sys
sys.path.insert(0, str(ROOT / 'scripts'))
from play_game import GameHost
from install_game import validate_package


class Game(GameHost):
    def __init__(self, name):
        self.saved = []
        super().__init__(ROOT / 'fs' / 'games' / f'{name}.lua', 123)

    def save_score(self, value):
        self.saved.append(value)
        super().save_score(value)

    @property
    def state(self):
        return self.call('inspect')

    def event(self, kind, x=0, y=0):
        self.call('event', kind, x, y)

    def update(self, dt=.033, x=0, y=0, joystick=False):
        self.call('update', dt, x, y, joystick)


class GamesTest(unittest.TestCase):
    def test_shipping_packages_have_valid_metadata_and_size(self):
        for path in (ROOT / 'fs' / 'games').glob('*.lua'):
            metadata, data = validate_package(path)
            self.assertEqual(metadata['id'], path.stem)
            self.assertGreater(len(data), 0)

    def test_packages_run_and_render_with_bounded_memory(self):
        for name in ('flappy', 'garage', 'tetris', 'whack'):
            with self.subTest(name=name):
                game = Game(name)
                self.assertEqual(game.metadata['api'], 1)
                self.assertEqual(game.metadata['id'], name)
                game.draw()
                game.event(0)
                for i in range(1500):
                    if i % 7 == 0:
                        game.event(i % 5)
                    game.update(y=math.sin(i / 30), joystick=True)
                    game.draw()
                self.assertLess(game.lua.get_memory_used(), 256 * 1024)

    def test_flappy_ground_collision_saves_score_and_can_restart(self):
        game = Game('flappy')
        game.event(0)
        for _ in range(100):
            game.update()
        self.assertEqual(game.state.state, 2)
        self.assertEqual(game.saved, [])  # No NVS write unless the score improves.
        game.event(0)
        self.assertEqual(game.state.state, 1)
        game.event(0)
        self.assertEqual(game.state.v, -76)

    def test_flappy_pass_and_difficulty(self):
        game = Game('flappy'); game.event(0)
        game.state.pillars[1].x = 16
        game.state.pillars[1].y = game.state.y
        game.update(.001)
        self.assertEqual(game.state.score, 1)
        self.assertAlmostEqual(game.state.gap, 25.9)
        self.assertAlmostEqual(game.state.speed, 32.3)

    def test_tetris_clear_scoring_and_collapse(self):
        game = Game('tetris'); game.event(0)
        s = game.state
        # Vertical I fills the final column in the bottom four rows.
        for y in range(16, 20):
            for x in range(9):
                s.board[y * 10 + x + 1] = 2
        s.piece, s.rot, s.x, s.y = 1, 1, 7, 16
        game.event(5, 50, 40); game.event(7, 50, 60); game.event(6, 50, 60)
        self.assertEqual(s.lines, 4)
        self.assertEqual(s.score, 800)
        self.assertEqual(s.flash, 130)
        game.update(.1); game.update(.1)
        self.assertTrue(all(s.board[i] == 0 for i in range(1, 201)))

    def test_tetris_hold_once_per_piece(self):
        game = Game('tetris'); game.event(0)
        first = game.state.piece
        game.event(5, 50, 50); game.event(7, 50, 30); game.event(6, 50, 30)
        self.assertEqual(game.state.hold, first)
        current = game.state.piece
        game.event(5, 50, 50); game.event(7, 50, 30); game.event(6, 50, 30)
        self.assertEqual(game.state.piece, current)
        self.assertEqual(game.state.hold, first)

    def test_whack_golden_combo_croissant_and_wine(self):
        game = Game('whack'); game.event(0)
        s = game.state
        def hit(kind):
            h = s.holes[s.target]
            h.phase, h.kind, h.pop = 2, kind, 1
            game.event(0)
        for _ in range(5): hit(0)
        self.assertEqual(s.score, 6)  # Fifth hit starts x2.
        hit(1)
        self.assertEqual(s.score, 16)
        hit(2)
        self.assertEqual(s.lives, 2)
        self.assertEqual(s.combo, 0)
        hit(4)
        self.assertEqual(s.lives, 5)

    def test_whack_escape_game_over_guard_and_stick_target(self):
        game = Game('whack'); game.event(0)
        game.update(y=1, joystick=True)
        self.assertEqual(game.state.target, 1)
        s = game.state
        s.lives = 1
        h = s.holes[1]
        h.kind, h.phase, h.pop = 0, 3, .01
        game.update()
        self.assertEqual(s.state, 2)
        game.event(0)
        self.assertEqual(game.state.state, 2)
        for _ in range(25): game.update()
        game.event(0)
        self.assertEqual(game.state.state, 1)


GROUND, PLATFORM, BATTERY, DRONE, GOAL, FLAG, SHIELD, MAGNET, TURBO = range(9)
READY, PLAYING, CRASHED, CLEARED, WON, OVER = range(6)
BUTTON, UP, DOWN, LEFT, RIGHT, TOUCH = range(6)


class GarageTest(unittest.TestCase):
    def ride(self, direction=DOWN):
        game = Game('garage')
        game.event(BUTTON)
        game.event(direction)
        return game

    def ticks(self, game, count=1, dt=1 / 60):
        for _ in range(count):
            game.update(dt)

    def objects(self, game, *kinds):
        return [o for o in game.state.objects.values() if not kinds or o.kind in kinds]

    def put(self, game, x, y, w, h, kind):
        objects = game.state.objects
        objects[len(objects) + 1] = game.lua.table(x=x, y=y, w=w, h=h, kind=kind, active=True, home=x, direction=1)
        return objects[len(objects)]

    def arena(self):
        """Flat ground and nothing else."""
        game = self.ride()
        game.state.invulnerable = 0
        game.state.objects = game.lua.table()
        self.put(game, 0, 74, 100, 26, GROUND)
        return game

    def fall(self, game, x=154):
        game.state.direction = 0
        game.state.x, game.state.y = x, 90
        self.ticks(game, 100)

    def test_waits_for_the_start_then_rides_and_jumps_on_a_crate(self):
        game = Game('garage')
        self.ticks(game, 60)
        self.assertEqual((game.state.state, game.state.lives, game.state.x), (READY, 3, 26))
        for kind in (DOWN, LEFT, RIGHT):
            game.event(kind)
            self.assertEqual(game.state.state, READY)
        game.event(BUTTON)
        self.ticks(game, 180)
        self.assertLessEqual(game.state.x, 56.01)  # The crate stops the rider.
        self.assertTrue(game.state.grounded)
        game.event(UP)
        heights = []
        for _ in range(90):
            self.ticks(game)
            heights.append(game.state.grounded and game.state.y)
        self.assertIn(62, heights)

    def test_no_second_jump_in_the_air_and_the_left_edge_holds(self):
        game = self.ride()
        game.event(BUTTON)
        self.ticks(game, 4)
        speed = game.state.vy
        game.event(BUTTON)
        self.ticks(game)
        self.assertGreater(game.state.vy, speed)
        self.ticks(game, 100)
        self.assertEqual((game.state.grounded, game.state.y), (True, 74))
        game.event(LEFT)
        self.ticks(game, 180)
        self.assertEqual((game.state.x, game.state.facing), (4, -1))

    def test_a_second_push_down_rolls_on(self):
        game = self.ride(RIGHT)
        for first, direction in ((RIGHT, 1), (LEFT, -1)):
            game.event(first)
            self.ticks(game, 60)
            game.event(DOWN)
            self.assertEqual(game.state.direction, 0)
            self.ticks(game, 60)
            self.assertEqual(game.state.vx, 0)
            game.event(DOWN)
            self.assertEqual(game.state.direction, direction)

    def test_touch_steers_with_the_buttons_and_jumps_elsewhere(self):
        game = self.ride()
        for x, direction in ((25, -1), (50, 0), (75, 1)):
            game.event(TOUCH, x, 84)
            self.assertEqual(game.state.direction, direction)
        self.assertEqual(game.state.jump_buffer, 0)
        game.event(TOUCH, 50, 50)
        self.ticks(game)
        self.assertLess(game.state.vy, 0)

    def test_three_falls_end_the_ride_and_the_next_one_starts_fresh(self):
        game = self.ride()
        game.state.score = 200
        for lives in (2, 1, 0):
            self.fall(game)
            self.assertEqual(game.state.lives, lives)
            self.assertEqual(game.state.state, CRASHED if lives else OVER)
            if lives:
                game.event(BUTTON)
                self.assertEqual((game.state.state, game.state.x), (PLAYING, 26))
        self.assertEqual(game.saved, [200])  # Only when the score improves on the 123 of before.
        game.event(BUTTON)
        s = game.state
        self.assertEqual((s.state, s.lives, s.level, s.lap, s.score, s.ride_seconds, s.best),
                         (PLAYING, 3, 0, 0, 0, 0, 200))

    def test_a_low_score_is_not_saved(self):
        game = self.ride()
        self.fall(game)
        self.assertEqual(game.saved, [])

    def test_the_flag_saves_the_place(self):
        game = self.ride()
        game.state.x = game.state.flag
        self.ticks(game)
        self.assertTrue(game.state.checkpoint)
        self.fall(game, 274)
        self.assertEqual(game.state.state, CRASHED)
        game.event(BUTTON)
        self.assertEqual((game.state.x, game.state.checkpoint), (game.state.flag + 6, True))

    def test_a_battery_counts_once(self):
        game = self.ride()
        battery = self.objects(game, BATTERY)[0]
        game.state.x, game.state.y, game.state.vy = battery.x + 2, battery.y + 5, 0
        for _ in range(2):
            self.ticks(game)
            self.assertEqual((battery.active, game.state.score, game.state.stage_batteries), (False, 10, 1))

    def test_drones_burst_from_above_and_hurt_from_the_side(self):
        game = self.arena()
        s = game.state
        drone = self.put(game, 40, 67, 8, 7, DRONE)
        s.x, s.y, s.vy, s.grounded = drone.x + 4, drone.y - .1, 20, False
        self.ticks(game)
        self.assertEqual((drone.active, s.score), (False, 25))
        self.assertLess(s.vy, 0)
        game = self.ride()
        game.state.x = 212
        self.ticks(game)
        self.assertEqual(game.state.state, PLAYING)  # Safe right after the start.
        game.state.invulnerable = 0
        self.ticks(game)
        self.assertEqual(game.state.state, CRASHED)

    def test_a_long_frame_slows_the_game(self):
        game = self.ride(RIGHT)
        game.update(10)
        self.assertLess(game.state.x, 28)

    def test_jump_height_and_time(self):
        game = self.ride()
        game.event(BUTTON)
        heights = [74]
        while len(heights) == 1 or not game.state.grounded:
            self.ticks(game, 1, 1.0001 / 120)
            heights.append(game.state.y)
            self.assertLess(len(heights), 240)
        self.assertTrue(.7 < len(heights) / 120 < .82, len(heights))
        self.assertTrue(21 < 74 - min(heights) < 23, min(heights))

    def test_speed_grows_only_while_riding(self):
        game = Game('garage')
        speed = game.lua.globals().riding_speed
        self.ticks(game, 600)
        self.assertEqual((game.state.ride_seconds, speed()), (0, 40))
        game.event(BUTTON); game.event(DOWN)
        self.ticks(game, 600)
        self.assertAlmostEqual(speed(), 44.5, delta=.1)
        self.ticks(game, 3600)
        self.assertEqual(speed(), 60)
        game.state.level = 2
        self.assertEqual(speed(), 64)
        game.state.state = CRASHED
        seconds = game.state.ride_seconds
        self.ticks(game, 600)
        game.event(BUTTON)
        self.assertEqual(game.state.ride_seconds, seconds)

    def test_batteries_stars_and_trails(self):
        game = self.ride()
        s, finish = game.state, 0
        for stage in range(3):
            self.assertGreater(s.finish, finish)
            finish = s.finish
            batteries = self.objects(game, BATTERY)
            self.assertGreaterEqual(len(batteries), 5)
            for count, battery in enumerate(batteries, 1):
                s.x, s.y, s.vx, s.vy = battery.x + 2, battery.y + 5, 0, 0
                self.ticks(game)
                self.assertEqual((battery.active, s.stage_batteries, s.lives), (False, count, 3))
                self.assertEqual(s.combo, min(count, 4))
            s.x, s.y, s.vy = s.flag + 6, 74, 0
            self.ticks(game, 180)
            self.assertEqual(s.combo, 0)
            s.x, s.y, s.vy = s.finish + 4, 74, 0
            self.ticks(game)
            self.assertEqual((s.stars, s.total_stars), (3, stage * 3 + 3))
            score = s.score
            self.ticks(game, 60)
            self.assertEqual(s.score, score)
            if stage < 2:
                self.assertEqual(s.state, CLEARED)
                game.event(BUTTON); game.event(DOWN)
                self.assertEqual((s.stage_batteries, s.stars), (0, 0))
        self.assertEqual(s.state, WON)
        game.event(BUTTON)
        self.assertEqual((s.total_stars, s.lives, s.lap, s.level), (0, 3, 1, 0))
        s.stage_crashes, s.x, s.y = 1, s.finish + 4, 74
        self.ticks(game)
        self.assertEqual((s.stars, s.total_stars), (1, 1))

    def test_the_fifth_battery_gives_a_life(self):
        game = self.arena()
        game.state.lives, game.state.stage_batteries = 2, 4
        self.put(game, 24, 62, 5, 7, BATTERY)
        self.ticks(game, 2)
        self.assertEqual((game.state.lives, game.state.score), (3, 10))

    def test_power_ups_work_pause_and_end(self):
        for kind in (SHIELD, MAGNET, TURBO):
            with self.subTest(kind=kind):
                game = self.arena()
                s, speed = game.state, game.lua.globals().riding_speed
                normal = speed()
                item = self.put(game, 24, 62, 6, 8, kind)
                self.ticks(game)
                self.assertFalse(item.active)
                if kind == MAGNET:
                    target = self.put(game, 44, 50, 5, 7, BATTERY)
                else:
                    target = self.put(game, 24, 67, 8, 7, DRONE)
                self.ticks(game)
                self.assertEqual((target.active, s.lives), (False, 3))
                self.assertEqual(speed() > normal + 7, kind == TURBO)
                s.state = CLEARED
                left = s.shield, s.magnet, s.turbo
                self.ticks(game, 600)
                self.assertEqual((s.shield, s.magnet, s.turbo), left)
                s.state = PLAYING
                self.ticks(game, 600)
                self.assertEqual((s.shield, s.magnet, s.turbo), (0, 0, 0))
                self.put(game, 24, 67, 8, 7, DRONE)
                self.ticks(game)
                self.assertEqual((s.state, s.lives), (CRASHED, 2))
                game.event(BUTTON)
                self.assertFalse(item.active)

    def test_power_ups_do_not_help_in_a_pit(self):
        game = self.arena()
        game.state.shield = game.state.turbo = 10
        self.fall(game, 120)
        self.assertEqual((game.state.state, game.state.lives), (CRASHED, 2))

    def test_laps_get_harder_and_keep_score_and_lives(self):
        game = self.ride()
        s, speed = game.state, game.lua.globals().riding_speed
        s.lives, s.score, s.ride_seconds = 2, 123, 12
        enemies, fastest = 0, 0
        for lap in range(11):
            for level in range(3):
                self.assertEqual((s.lap, s.level), (lap, level))
                ground = self.objects(game, GROUND)
                for drone in self.objects(game, DRONE):
                    if drone.y == 67:
                        self.assertTrue(any(drone.home - 7 >= g.x and drone.home + 15 <= g.x + g.w for g in ground))
                if level == 0:
                    count = len(self.objects(game, DRONE))
                    self.assertTrue(count > enemies if lap <= 5 else count >= enemies)
                    self.assertTrue(fastest <= speed() <= 76)
                    enemies, fastest = count, speed()
                s.state = WON if level == 2 else CLEARED
                game.event(BUTTON)
            self.assertEqual((s.score, s.lives, s.ride_seconds), (123, 2, 12))

    def test_all_trails_can_be_ridden_also_at_full_speed(self):
        # Only the ground: a simple rider that brakes and jumps. It does not plan for drones.
        for seconds in (0, 120):
            with self.subTest(seconds=seconds):
                game = self.ride()
                s = game.state
                s.ride_seconds = seconds
                for level in range(3):
                    solid = []
                    for o in self.objects(game):
                        if o.kind == DRONE or o.kind >= SHIELD: o.active = False
                        if o.kind <= PLATFORM: solid.append((o.kind, o.x, o.y, o.w, o.h))
                    for _ in range(6000):
                        if s.state != PLAYING: break
                        s.direction = 0 if s.vx > 38 else 1
                        if s.grounded:
                            x, y = s.x, s.y
                            if any(0 < ox - x < 15 and oy < y < oy + h + 14 if kind == PLATFORM else
                                   oy == y and 0 <= x - ox and 0 < ox + w - x < 6 for kind, ox, oy, w, h in solid):
                                game.event(BUTTON)
                        self.ticks(game)
                    self.assertEqual((s.state, s.stage_crashes, s.checkpoint, s.lives),
                                     (WON if level == 2 else CLEARED, 0, True, 3))
                    game.event(BUTTON)
                self.assertGreaterEqual(s.score, 300)
                self.assertEqual((s.state, s.level, s.lap), (PLAYING, 0, 1))

    def test_every_picture_stays_within_the_limits(self):
        for width, height, square in ((240, 240, False), (466, 466, False), (410, 502, True)):
            game = Game('garage')
            game.screen = (width, height, square, True, True)
            for state in range(6):
                game.state.state = state
                for level in range(3):
                    game.state.level = level
                    game.draw()
            game.state.state, game.state.level = WON, 1
            game.state.lap = 8
            game.event(BUTTON); game.state.state = CLEARED; game.event(BUTTON); game.state.state = CLEARED; game.event(BUTTON)
            for camera in range(0, 496, 5):
                game.state.camera, game.state.x = camera, camera + 30
                self.assertLess(len(game.draw()), 120)

    def test_music_goes_on_after_a_sound(self):
        game = self.ride()
        game.effects.clear()
        self.ticks(game, 150, .033)
        self.assertEqual(sum(e[0] == 'sequence' for e in game.effects), 7)
        game.effects.clear()
        game.event(BUTTON)
        self.ticks(game, 6, .033)
        self.assertEqual([len(e[1]) for e in game.effects], [2, 6])

    def test_the_packed_pictures_are_those_of_the_svg_files(self):
        import pack_game_assets
        self.assertIn(pack_game_assets.garage_art(), (ROOT / 'fs/games/garage.lua').read_text(encoding='utf-8'))


class PreviewTest(unittest.TestCase):
    def test_idle_and_ignored_events_do_not_request_redraw(self):
        for name in ('flappy', 'garage', 'whack', 'tetris'):
            host = GameHost(ROOT / 'fs' / 'games' / f'{name}.lua')
            self.assertIs(host.call('update', .033, 0, 0, True), False)
            self.assertIs(host.call('event', 7, 0, 0), False)
            host.call('event', 0, 0, 0)
            self.assertIsNot(host.call('update', .033, 0, 0, True), False)

    def test_whack_supports_firmware_requiring_omitted_sprite_tint(self):
        host = GameHost(ROOT / 'fs' / 'games' / 'whack.lua')
        host.lua.execute('''
            local sprite = game.sprite
            game.sprite = function(...)
                assert(select('#', ...) == 5 or type(select(6, ...)) == 'number',
                       'sprite tint must be omitted or numeric')
                return sprite(...)
            end
        ''')
        host.draw()
        host.call('event', 0, 0, 0)
        for _ in range(120):
            host.call('update', .033, 0, 0, True)
            host.draw()

    def test_runaway_callback_is_stopped(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'loop.lua'
            path.write_text('-- pubmote-game {"api":1}\nfunction init() while true do end end')
            with self.assertRaisesRegex(Exception, 'instruction budget'):
                GameHost(path)

    def test_drawing_limit_is_enforced(self):
        host = GameHost(ROOT / 'fs' / 'games' / 'flappy.lua')
        for _ in range(512):
            host.rect(0, 0, 1, 1, 0)
        with self.assertRaisesRegex(ValueError, 'Drawing budget'):
            host.rect(0, 0, 1, 1, 0)


if __name__ == '__main__':
    unittest.main()
