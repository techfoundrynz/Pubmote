//! What the installed pet does. [`reaction`], [`habit`] and [`PetPlayer`] hold the pure behaviour table,
//! driven by time passed in from the UI loop.
use crate::control::connection::ConnectionState::{self, *};
use crate::telemetry_types::RemoteChargeState;
use Animation::*;

/// The rows of the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Animation {
    Idle,
    RunRight,
    RunLeft,
    Wave,
    Jump,
    Failed,
    Waiting,
    Working,
    Review,
}
impl Animation {
    pub const ALL: [Animation; 9] = [Idle, RunRight, RunLeft, Wave, Jump, Failed, Waiting, Working, Review];
    /// Not every row is full.
    pub const fn frames(self) -> usize {
        match self {
            RunRight | RunLeft | Failed => 8,
            Wave => 4,
            Jump => 5,
            Idle | Waiting | Working | Review => 6,
        }
    }
}

/// Which page currently hosts the pet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PetScreen {
    Stats,
    Charge,
    Menu,
    Other,
}

/// Short micro-bubble cue shown beside the pet when not riding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PetCue {
    None,
    Hi,
    Question,
    Low,
    Full,
    Sleep,
    Alert,
    Bye,
}
impl PetCue {
    /// Short plain-English text using only ASCII characters from the embedded fonts.
    pub const fn text(self) -> &'static str {
        match self {
            PetCue::None => "",
            PetCue::Hi => "Hi!",
            PetCue::Question => "?",
            PetCue::Low => "Low!",
            PetCue::Full => "Full!",
            PetCue::Sleep => "zZz",
            PetCue::Alert => "!",
            PetCue::Bye => "Bye?",
        }
    }
    /// Visual tone: 0 = standard accent, 1 = warning, 2 = success, 3 = dim.
    pub const fn kind(self) -> i32 {
        match self {
            PetCue::Low | PetCue::Bye => 1,
            PetCue::Full => 2,
            PetCue::Sleep => 3,
            _ => 0,
        }
    }
}

/// Discrete UI events forwarded to the pet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PetEvent {
    /// User tapped directly on the pet.
    TapPet,
    /// User tapped empty space on the Stats stage, target in -100..=100.
    TapStage(i8),
    /// User tapped a secondary stat readout (-1 left, +1 right).
    StatTapped(i8),
    /// Remote was picked up / double-tapped or charge screen woke from dark.
    PickedUp,
    /// Active screen changed.
    ScreenEntered(PetScreen),
}

/// A battery with so many percent or less is low. The symbol of the battery is red then too.
pub const PET_LOW_BATTERY: u8 = 20;
/// Slower than this, in km/h, the board stands.
const STANDS: f32 = 1.0;
/// Milliseconds for a frame.
pub const CALM: i64 = 300;
pub const LIVELY: i64 = 200;
pub const STEP_MS: i64 = 160;
pub const FAST: i64 = 120;
pub const DOZE_MS: i64 = 600;

/// Standing still this long after riding yields center stage to the pet.
pub const STAGE_SETTLE_MS: i64 = 2_500;
/// Untouched this long on Stats while not riding enters slow resting mode.
pub const LONG_IDLE_MS: i64 = 45_000;
/// One walk step in normalized -100..=100 roam coordinates (4 steps to the edge).
pub const STEP_DELTA: i8 = 25;

const TRIPLE_TAP_WINDOW_MS: i64 = 2_500;
const TRIPLE_TAP_COOLDOWN_MS: i64 = 5_000;
const STAT_REACT_COOLDOWN_MS: i64 = 4_000;
const PICKUP_COOLDOWN_MS: i64 = 15_000;
const STICK_JUMP_COOLDOWN_MS: i64 = 2_000;
const WALK_WAVE_COOLDOWN_MS: i64 = 2_500;
const PATROL_INTERVAL_MS: i64 = 8_000;
const CUE_SHORT_MS: i64 = 1_800;
const CUE_LONG_MS: i64 = 2_500;
const STICK_WALK_DEADZONE: f32 = 0.35;
const STICK_JUMP_THRESHOLD: f32 = 0.55;

/// What the pet knows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PetScene {
    pub link: ConnectionState,
    /// km/h, negative for backwards.
    pub speed: f32,
    /// The page shows a warning of the board.
    pub warning: bool,
    pub board_low: bool,
    pub remote_low: bool,
    pub charge: RemoteChargeState,
    /// Nothing moves.
    pub pocket_mode: bool,
    pub screen: PetScreen,
    /// Stick axes in -1..=1; only read when disconnected on Stats.
    pub stick_x: f32,
    pub stick_y: f32,
    /// True while Shutdown is highlighted in the Menu.
    pub menu_shutdown_focused: bool,
}
impl PetScene {
    pub const START: PetScene = PetScene {
        link: Disconnected,
        speed: 0.0,
        warning: false,
        board_low: false,
        remote_low: false,
        charge: RemoteChargeState::Unknown,
        pocket_mode: false,
        screen: PetScreen::Stats,
        stick_x: 0.0,
        stick_y: 0.0,
        menu_shutdown_focused: false,
    };
    /// True when the board is actively moving.
    pub fn riding(&self) -> bool {
        self.link == Connected && self.speed.abs() >= STANDS
    }
}

/// What the pet does once when something changes. The first line that fits wins.
pub fn reaction(before: &PetScene, now: &PetScene) -> Option<Animation> {
    match (before.link, now.link) {
        _ if now.warning && !before.warning => Some(Failed),
        _ if now.board_low && !before.board_low => Some(Failed),
        _ if now.remote_low && !before.remote_low => Some(Failed),
        (Connected, Reconnecting) => Some(Failed),
        // Nobody answered. When the user ends the link, it was connected before.
        (Connecting | Reconnecting, Disconnected) => Some(Failed),
        (Disconnected | Connecting | Reconnecting, Connected) => Some(Wave),
        _ if before.charge == RemoteChargeState::Charging && now.charge == RemoteChargeState::Done => Some(Jump),
        _ => None,
    }
}

/// Micro-bubble cue paired with a state-change reaction.
pub fn reaction_cue(before: &PetScene, now: &PetScene) -> (PetCue, i64) {
    match (before.link, now.link) {
        _ if now.warning && !before.warning => (PetCue::None, 0),
        _ if (now.board_low && !before.board_low) || (now.remote_low && !before.remote_low) => {
            (PetCue::Low, CUE_LONG_MS)
        }
        (Connected, Reconnecting) | (Connecting | Reconnecting, Disconnected) => (PetCue::Question, CUE_SHORT_MS),
        (Disconnected | Connecting | Reconnecting, Connected) => (PetCue::Hi, CUE_SHORT_MS),
        _ if before.charge == RemoteChargeState::Charging && now.charge == RemoteChargeState::Done => {
            (PetCue::Full, CUE_LONG_MS)
        }
        _ => (PetCue::None, 0),
    }
}

/// What it does the rest of the time, with the milliseconds for a frame. `None` hides it.
pub fn habit(now: &PetScene) -> Option<(Animation, i64)> {
    let pace = match now.speed.abs() {
        speed if speed < 10.0 => CALM,
        speed if speed < 20.0 => LIVELY,
        _ => FAST,
    };
    if now.warning {
        return None;
    }
    if now.screen == PetScreen::Menu {
        return Some((if now.menu_shutdown_focused { Failed } else { Idle }, CALM));
    }
    match now.link {
        Connected if now.speed >= STANDS => Some((RunRight, pace)),
        Connected if now.speed <= -STANDS => Some((RunLeft, pace)),
        Connecting | Reconnecting if now.screen == PetScreen::Stats => Some((Waiting, CALM)),
        _ if now.charge == RemoteChargeState::Charging => Some((Working, CALM)),
        _ if now.charge == RemoteChargeState::Done => Some((Review, CALM)),
        Connecting | Reconnecting => Some((Waiting, CALM)),
        _ => Some((Idle, CALM)),
    }
}

/// One frame, its stage/position metadata, and how long it stays.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PetFrame {
    pub animation: Animation,
    pub column: usize,
    pub ms: i64,
    /// True when the pet has center stage (not riding, not warning, not pocket mode).
    pub stage: bool,
    /// Horizontal offset in -100..=100 of the panel's safe roam range.
    pub offset_x: i8,
    /// Stage opacity in percent (80 when resting, 100 normally).
    pub brightness: u8,
    /// Optional short cue pill (always `PetCue::None` while riding or warning).
    pub cue: PetCue,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PostWalk {
    Wave,
    Review,
}

pub struct PetPlayer {
    before: PetScene,
    /// The reaction that plays, and how many of its frames are left.
    once: Option<(Animation, usize)>,
    last: (Animation, usize),
    /// Whether the pet currently holds center stage on Stats.
    stage: bool,
    /// Timestamp when the board slowed below `STANDS` while connected.
    stopped_since: Option<i64>,
    /// Current and target horizontal offset in -100..=100.
    offset_x: i8,
    target_x: i8,
    post_walk: Option<PostWalk>,
    /// Active timed cue and when it expires.
    cue: PetCue,
    cue_until: i64,
    /// Long-idle tracking.
    last_activity: i64,
    dozing: bool,
    /// Patrol pacing while Connecting/Reconnecting.
    last_patrol: i64,
    patrol_dir: i8,
    /// Tap burst & reaction cooldowns.
    tap_count: u8,
    last_tap: i64,
    last_triple_tap: i64,
    last_stat_react: i64,
    last_pickup: i64,
    last_stick_jump: i64,
    last_walk_wave: i64,
}
impl PetPlayer {
    pub const fn new() -> PetPlayer {
        PetPlayer {
            before: PetScene::START,
            once: None,
            last: (Idle, 0),
            stage: true,
            stopped_since: None,
            offset_x: 0,
            target_x: 0,
            post_walk: None,
            cue: PetCue::None,
            cue_until: 0,
            last_activity: 0,
            dozing: false,
            last_patrol: 0,
            patrol_dir: 1,
            tap_count: 0,
            last_tap: -100_000,
            last_triple_tap: -100_000,
            last_stat_react: -100_000,
            last_pickup: -100_000,
            last_stick_jump: -100_000,
            last_walk_wave: -100_000,
        }
    }
    fn quantize(target: i8) -> i8 {
        let clamped = target.clamp(-100, 100) as i16;
        let step = STEP_DELTA as i16;
        let rounded =
            if clamped >= 0 { (clamped + step / 2) / step * step } else { (clamped - step / 2) / step * step };
        rounded.clamp(-100, 100) as i8
    }
    fn react_frames(&mut self, animation: Animation, frames: usize) {
        self.once = Some((animation, frames));
        self.last = (animation, animation.frames() - 1);
    }
    fn react(&mut self, animation: Animation) {
        // Waving once is too short to see on connect.
        let times = if animation == Wave { 2 } else { 1 };
        self.react_frames(animation, times * animation.frames());
    }
    fn show_cue(&mut self, cue: PetCue, now_ms: i64, duration_ms: i64) {
        if cue == PetCue::None || duration_ms <= 0 {
            return;
        }
        self.cue = cue;
        self.cue_until = now_ms + duration_ms;
    }
    fn wake(&mut self, now_ms: i64) {
        self.last_activity = now_ms;
        if self.dozing {
            self.dozing = false;
            if self.cue == PetCue::Sleep {
                self.cue = PetCue::None;
                self.cue_until = 0;
            }
        }
    }
    /// The user touched the pet (convenience wrapper when no timestamp is needed).
    pub fn tap(&mut self) {
        self.event(PetEvent::TapPet, self.last_activity);
    }
    /// Feeds a discrete UI event to the pet. True if it does something new, so that its present frame ends.
    pub fn event(&mut self, event: PetEvent, now_ms: i64) -> bool {
        let before = (self.once, self.target_x, self.dozing);
        self.handle(event, now_ms);
        before != (self.once, self.target_x, self.dozing) || matches!(event, PetEvent::ScreenEntered(_))
    }
    fn handle(&mut self, event: PetEvent, now_ms: i64) {
        if self.before.warning || self.before.pocket_mode {
            return;
        }
        match event {
            PetEvent::TapPet => {
                self.wake(now_ms);
                self.target_x = self.offset_x;
                self.post_walk = None;
                if now_ms - self.last_tap <= TRIPLE_TAP_WINDOW_MS {
                    self.tap_count = self.tap_count.saturating_add(1);
                } else {
                    self.tap_count = 1;
                }
                self.last_tap = now_ms;
                if self.tap_count >= 3 && self.stage && now_ms - self.last_triple_tap >= TRIPLE_TAP_COOLDOWN_MS {
                    self.tap_count = 0;
                    self.last_triple_tap = now_ms;
                    self.react_frames(Wave, Wave.frames());
                    self.show_cue(PetCue::Alert, now_ms, CUE_SHORT_MS);
                } else {
                    self.react(Jump);
                }
            }
            PetEvent::TapStage(target) => {
                if !self.stage || self.before.screen != PetScreen::Stats || self.before.riding() {
                    return;
                }
                self.wake(now_ms);
                let q = Self::quantize(target);
                self.target_x = q;
                self.once = None;
                if q == self.offset_x {
                    self.react(Jump);
                } else if now_ms - self.last_walk_wave >= WALK_WAVE_COOLDOWN_MS {
                    self.post_walk = Some(PostWalk::Wave);
                } else {
                    self.post_walk = None;
                }
            }
            PetEvent::StatTapped(side) => {
                if !self.stage || self.before.screen != PetScreen::Stats || self.before.riding() {
                    return;
                }
                self.wake(now_ms);
                let target = if side < 0 { -50 } else { 50 };
                self.target_x = target;
                if now_ms - self.last_stat_react >= STAT_REACT_COOLDOWN_MS {
                    self.last_stat_react = now_ms;
                    if self.offset_x == target {
                        self.react_frames(Review, 3);
                    } else {
                        self.post_walk = Some(PostWalk::Review);
                    }
                }
            }
            PetEvent::PickedUp => {
                let can_greet = self.dozing || self.before.screen == PetScreen::Charge;
                self.wake(now_ms);
                if can_greet && self.stage && !self.before.riding() && now_ms - self.last_pickup >= PICKUP_COOLDOWN_MS {
                    self.last_pickup = now_ms;
                    self.react_frames(Wave, Wave.frames());
                    self.show_cue(PetCue::Alert, now_ms, CUE_SHORT_MS);
                }
            }
            PetEvent::ScreenEntered(screen) => {
                self.wake(now_ms);
                self.offset_x = 0;
                self.target_x = 0;
                self.post_walk = None;
                self.cue = PetCue::None;
                self.cue_until = 0;
                if screen != PetScreen::Stats {
                    self.once = None;
                }
            }
        }
    }
    /// The next frame without a clock (uses monotonic synthetic time for tests).
    pub fn next(&mut self, now: PetScene) -> Option<PetFrame> {
        let t = self.last_activity;
        self.next_at(now, t)
    }
    /// The next frame at `now_ms`, or `None` to hide the pet.
    pub fn next_at(&mut self, mut now: PetScene, now_ms: i64) -> Option<PetFrame> {
        // A battery recovers when the board stands. That is no news until the link or the charger changes.
        now.board_low |= self.before.board_low && now.link == Connected;
        now.remote_low |= self.before.remote_low && now.charge != RemoteChargeState::Charging;

        let link_changed = now.link != self.before.link;
        if let Some(animation) = reaction(&self.before, &now) {
            self.react(animation);
            let (cue, dur) = reaction_cue(&self.before, &now);
            self.show_cue(cue, now_ms, dur);
            self.wake(now_ms);
        } else if link_changed {
            self.wake(now_ms);
        }

        // Priority 1 & 2: warning and pocket mode immediately force Riding HUD and clear movement/cues.
        if now.pocket_mode {
            self.before = now;
            self.once = None;
            self.stage = false;
            self.stopped_since = None;
            self.offset_x = 0;
            self.target_x = 0;
            self.post_walk = None;
            self.cue = PetCue::None;
            self.cue_until = 0;
            self.dozing = false;
            self.last = (Idle, 0);
            return (!now.warning).then_some(PetFrame {
                animation: Idle,
                column: 0,
                ms: CALM,
                stage: false,
                offset_x: 0,
                brightness: 100,
                cue: PetCue::None,
            });
        }

        // Update prominence (Stage vs Riding HUD) with instant takeoff and 2.5s settle on stop.
        let riding = now.riding();
        if now.warning || (now.screen == PetScreen::Stats && riding) {
            self.stage = false;
            self.stopped_since = None;
            self.offset_x = 0;
            self.target_x = 0;
            self.post_walk = None;
            self.dozing = false;
            self.last_activity = now_ms;
            if now.warning || riding {
                self.cue = PetCue::None;
                self.cue_until = 0;
            }
        } else if now.screen != PetScreen::Stats || matches!(now.link, Disconnected | Connecting) {
            // During a ride the main screen must have the speed from the start when it comes back.
            self.stage = !riding;
            self.stopped_since = None;
            if now.screen != PetScreen::Stats {
                self.offset_x = 0;
                self.target_x = 0;
                self.post_walk = None;
            }
        } else if !self.stage && now.link == Connected {
            // A link that is lost during a ride changes nothing: the speed stays until it is back or given up.
            // Connected and standing after a ride: hold Riding HUD until settled.
            let since = *self.stopped_since.get_or_insert(now_ms);
            if now_ms - since >= STAGE_SETTLE_MS {
                self.stage = true;
                self.stopped_since = None;
            }
        }

        // Stick awareness when disconnected on Stats (never interferes with board control).
        if self.stage && now.screen == PetScreen::Stats && now.link == Disconnected {
            if now.stick_x > STICK_WALK_DEADZONE {
                self.wake(now_ms);
                self.target_x = self.offset_x.saturating_add(STEP_DELTA).min(100);
                self.post_walk = None;
            } else if now.stick_x < -STICK_WALK_DEADZONE {
                self.wake(now_ms);
                self.target_x = self.offset_x.saturating_sub(STEP_DELTA).max(-100);
                self.post_walk = None;
            } else if now.stick_y > STICK_JUMP_THRESHOLD && now_ms - self.last_stick_jump >= STICK_JUMP_COOLDOWN_MS {
                self.wake(now_ms);
                self.last_stick_jump = now_ms;
                self.react(Jump);
            }
        }

        // Gentle occasional pacing step while searching for the board.
        let searching = now.screen == PetScreen::Stats && matches!(now.link, Connecting | Reconnecting);
        if self.stage && searching && self.once.is_none() && self.offset_x == self.target_x {
            if now_ms - self.last_patrol >= PATROL_INTERVAL_MS {
                self.last_patrol = now_ms;
                self.target_x = self.patrol_dir * 50;
                self.patrol_dir = -self.patrol_dir;
                self.post_walk = None;
            }
        } else if !searching {
            self.last_patrol = now_ms;
        }

        // Long idle: return to center, then slow down and doze.
        let can_doze = self.stage
            && now.screen == PetScreen::Stats
            && !searching
            && !riding
            && !matches!(now.charge, RemoteChargeState::Charging | RemoteChargeState::Done);
        if can_doze && self.once.is_none() && now_ms - self.last_activity >= LONG_IDLE_MS {
            if self.offset_x != 0 {
                self.target_x = 0;
                self.post_walk = None;
            } else {
                self.dozing = true;
            }
        } else if !can_doze {
            self.dozing = false;
        }

        self.before = now;

        // Expire transient cue.
        if self.cue != PetCue::None && now_ms >= self.cue_until {
            self.cue = PetCue::None;
        }

        // Decide animation and frame duration.
        let (animation, ms) = if let Some((animation, left)) = self.once {
            self.once = (left > 1).then_some((animation, left - 1));
            (animation, LIVELY)
        } else if !now.warning && self.stage && now.screen == PetScreen::Stats && self.offset_x != self.target_x {
            let dir = if self.target_x > self.offset_x { 1 } else { -1 };
            let next_x = (self.offset_x as i16 + dir as i16 * STEP_DELTA as i16) as i8;
            self.offset_x = if dir > 0 { next_x.min(self.target_x) } else { next_x.max(self.target_x) };
            if self.offset_x == self.target_x {
                match self.post_walk.take() {
                    Some(PostWalk::Wave) => {
                        self.last_walk_wave = now_ms;
                        self.react_frames(Wave, Wave.frames());
                    }
                    Some(PostWalk::Review) => self.react_frames(Review, 3),
                    None => {}
                }
            }
            (if dir > 0 { RunRight } else { RunLeft }, STEP_MS)
        } else if self.dozing {
            (Idle, DOZE_MS)
        } else {
            habit(&now)?
        };

        let column = if self.last.0 == animation { (self.last.1 + 1) % animation.frames() } else { 0 };
        self.last = (animation, column);

        let cue = if !self.stage || now.warning || riding {
            PetCue::None
        } else if now.screen == PetScreen::Menu && now.menu_shutdown_focused {
            PetCue::Bye
        } else if self.dozing {
            PetCue::Sleep
        } else {
            self.cue
        };
        let brightness = if self.dozing { 80 } else { 100 };

        Some(PetFrame { animation, column, ms, stage: self.stage, offset_x: self.offset_x, brightness, cue })
    }
}
impl Default for PetPlayer {
    fn default() -> Self {
        Self::new()
    }
}
