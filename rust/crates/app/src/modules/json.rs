//! JSON with the exact output of cJSON's `PrintUnformatted`, which the web
//! flasher and the settings protocol depend on.
use alloc::{string::String, vec::Vec};
#[derive(Clone, PartialEq, Debug)]
pub enum Json { Null, Bool(bool), Number(f64), String(String), Array(Vec<Json>), Object(Vec<(String, Json)>) }
impl Json {
    pub fn object() -> Json { Json::Object(Vec::new()) }
    /// Appends a member to an object, like `cJSON_AddItemToObject`.
    pub fn add(&mut self, _key: &str, _value: impl Into<Json>) -> &mut Json { todo!() }
    /// First member with this exact name.
    pub fn get(&self, _key: &str) -> Option<&Json> { todo!() }
    pub fn to_text(&self) -> String { todo!() }
    /// `cJSON_ParseWithOpts(.., require_null_terminated = true)`.
    pub fn parse(_text: &str) -> Option<Json> { todo!() }
}
impl From<bool> for Json { fn from(v: bool) -> Json { Json::Bool(v) } }
impl From<f64> for Json { fn from(v: f64) -> Json { Json::Number(v) } }
impl From<i32> for Json { fn from(v: i32) -> Json { Json::Number(v as f64) } }
impl From<u32> for Json { fn from(v: u32) -> Json { Json::Number(v as f64) } }
impl From<&str> for Json { fn from(v: &str) -> Json { Json::String(v.into()) } }
impl From<Vec<Json>> for Json { fn from(v: Vec<Json>) -> Json { Json::Array(v) } }
