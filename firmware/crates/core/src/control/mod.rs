//! Decisions of the vehicle control path. Boards depend on the order, limits and periods, and
//! `tests/golden/radio/timeline.txt` checks them. Do not change them as an optimisation.
pub mod connection;
pub mod lights;
pub mod receiver;
pub mod transmitter;
pub mod utilization;
