//! Decisions of the vehicle control path. Order, limits and periods are those of
//! the C code; `tests/golden/radio/timeline.txt` checks them. Do not change them
//! as an optimisation.
pub mod connection;
pub mod receiver;
pub mod transmitter;
pub mod utilization;
