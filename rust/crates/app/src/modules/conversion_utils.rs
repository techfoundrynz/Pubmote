pub const MILES_LABEL: &str = "MI";
pub const KILOMETERS_LABEL: &str = "KM";
pub const MILES_PER_HOUR_LABEL: &str = "MPH";
pub const KILOMETERS_PER_HOUR_LABEL: &str = "KPH";
pub const FAHRENHEIT_LABEL: &str = "F";
pub const CELSIUS_LABEL: &str = "C";

// C calculates these in double precision and rounds once at the end.
pub fn convert_ms_to_kph(ms: f32) -> f32 {
    (ms as f64 * 3.6) as f32
}
pub fn convert_km_to_mi(km: f32) -> f32 {
    (km as f64 * 0.621371) as f32
}
/// The same ratio, per unit of time.
pub fn convert_kph_to_mph(kph: f32) -> f32 {
    convert_km_to_mi(kph)
}
pub fn convert_m_to_ft(m: f32) -> f32 {
    (m as f64 * 3.28084) as f32
}
pub fn convert_c_to_f(c: f32) -> f32 {
    (c as f64 * 1.8 + 32.0) as f32
}
