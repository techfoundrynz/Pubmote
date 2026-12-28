#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct RemoteData {
    pub js_y: f32,
    pub js_x: f32,
    pub bt_c: bool,
    pub bt_z: bool,
    pub is_rev: bool,
}
