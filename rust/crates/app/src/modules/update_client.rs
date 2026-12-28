use alloc::string::String;
use pm_hal::EspResult;
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Asset {
    pub url: String,
    pub tag: String,
}
/// Newest release asset per channel; `None` if the channel has none.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct AssetUrls {
    pub stable: Option<Asset>,
    pub prerelease: Option<Asset>,
    pub nightly: Option<Asset>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct FirmwareVersion {
    pub major: i32,
    pub minor: i32,
    pub patch: i32,
}
/// Lets the caller cancel an update until the image is about to be finalized.
pub trait OtaControl {
    fn cancelled(&self) -> bool;
    /// Atomically claims finalization against cancellation. Once it returns
    /// true, the caller must defer cancellation until `apply_ota` returns.
    fn begin_commit(&self) -> bool;
}
pub fn fetch_all_asset_urls(_asset_name: &str) -> EspResult<AssetUrls> {
    todo!()
}
pub fn parse_version_string(_version: &str) -> FirmwareVersion {
    todo!()
}
pub fn is_version_greater(_a: &FirmwareVersion, _b: &FirmwareVersion) -> bool {
    todo!()
}
/// Cancellation aborts the image without changing the boot partition.
pub fn apply_ota(_url: &str, _progress: Option<&dyn Fn(&str)>, _control: Option<&dyn OtaControl>) -> EspResult {
    todo!()
}
