//! What the installed pet does. [`reaction`] and [`habit`] are the table of all cases, [`PetPlayer`] plays it.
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

/// A battery with so many percent or less is low. The symbol of the battery is red then too.
pub const PET_LOW_BATTERY: u8 = 20;
/// Slower than this, in km/h, the board stands.
const STANDS: f32 = 1.0;
/// Milliseconds for a frame.
pub const CALM: i64 = 300;
pub const LIVELY: i64 = 200;
pub const FAST: i64 = 120;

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
    };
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
        _ => None,
    }
}
/// What it does the rest of the time, with the milliseconds for a frame. `None` hides it.
pub fn habit(now: &PetScene) -> Option<(Animation, i64)> {
    let pace = match now.speed.abs() {
        speed if speed < 10.0 => CALM,
        speed if speed < 20.0 => LIVELY,
        _ => FAST,
    };
    match now.link {
        _ if now.warning => None,
        Connected if now.speed >= STANDS => Some((RunRight, pace)),
        Connected if now.speed <= -STANDS => Some((RunLeft, pace)),
        Connecting | Reconnecting => Some((Waiting, CALM)),
        _ if now.charge == RemoteChargeState::Charging => Some((Working, CALM)),
        _ if now.charge == RemoteChargeState::Done => Some((Review, CALM)),
        _ => Some((Idle, CALM)),
    }
}

/// One frame, and how long it stays.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PetFrame {
    pub animation: Animation,
    pub column: usize,
    pub ms: i64,
}
pub struct PetPlayer {
    before: PetScene,
    /// The reaction that plays, and how many of its frames are left.
    once: Option<(Animation, usize)>,
    last: (Animation, usize),
}
impl PetPlayer {
    pub const fn new() -> PetPlayer {
        PetPlayer { before: PetScene::START, once: None, last: (Idle, 0) }
    }
    fn react(&mut self, animation: Animation) {
        // Waving once is too short to see.
        let times = if animation == Wave { 2 } else { 1 };
        self.once = Some((animation, times * animation.frames()));
        self.last = (animation, animation.frames() - 1);
    }
    /// The user touched the pet.
    pub fn tap(&mut self) {
        if !self.before.warning {
            self.react(Jump);
        }
    }
    /// The next frame, or `None` to hide the pet.
    pub fn next(&mut self, mut now: PetScene) -> Option<PetFrame> {
        // A battery recovers when the board stands. That is no news until the link or the charger changes.
        now.board_low |= self.before.board_low && now.link == Connected;
        now.remote_low |= self.before.remote_low && now.charge != RemoteChargeState::Charging;
        if let Some(animation) = reaction(&self.before, &now) {
            self.react(animation);
        }
        self.before = now;
        if now.pocket_mode {
            self.once = None;
            self.last = (Idle, 0);
            return (!now.warning).then_some(PetFrame { animation: Idle, column: 0, ms: CALM });
        }
        let (animation, ms) = match self.once {
            Some((animation, left)) => {
                self.once = (left > 1).then_some((animation, left - 1));
                (animation, LIVELY)
            }
            None => habit(&now)?,
        };
        let column = if self.last.0 == animation { (self.last.1 + 1) % animation.frames() } else { 0 };
        self.last = (animation, column);
        Some(PetFrame { animation, column, ms })
    }
}
impl Default for PetPlayer {
    fn default() -> Self {
        Self::new()
    }
}
