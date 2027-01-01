//! Vibration patterns.
c_enum! {
    pub enum HapticFeedbackPattern {
        None = 0, SingleClick = 1, DoubleClick = 2, TripleClick = 3, SoftBump = 4, SoftBuzz = 5, StrongBuzz = 6,
        Alert750ms = 7, Alert1000ms = 8, SharpTick = 9,
    }
}
