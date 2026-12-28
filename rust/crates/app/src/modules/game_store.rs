use alloc::{string::String, vec::Vec};
pub const GAME_MAX_BYTES: usize = 131_072;
pub const GAME_MAX_INSTALLED: usize = 12;
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct GameInfo { pub id: String, pub title: String, pub version: String }
pub fn game_store_mount() -> bool { todo!() }
pub fn game_store_list(_capacity: usize) -> Vec<GameInfo> { todo!() }
pub fn game_store_read(_id: &str) -> Option<Vec<u8>> { todo!() }
pub fn game_store_metadata(_source: &[u8]) -> Option<GameInfo> { todo!() }
pub fn game_store_register_console() { todo!() }
