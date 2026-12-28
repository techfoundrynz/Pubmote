//! Runs a recorded motion trace through the raise detector (`docs/raise-to-hbm.md`).
//!
//! `cargo run -p pm-core --example raise_trace_replay -- <monitor-log>` reads a full monitor log or the
//! CSV records alone. Gyro values and the recorded state are shown but do not drive the detector.
use pm_core::imu::raise_detector::RaiseDetector;
use std::process::ExitCode;

struct Record {
    ms: u64,
    accel: [f32; 3],
    valid: bool,
    recorded: i32,
}
fn parse(record: &str) -> Option<Record> {
    let mut fields = record.trim().split(',');
    let ms = fields.next()?.parse().ok()?;
    let mut float = || fields.next()?.parse::<f32>().ok();
    let accel = [float()?, float()?, float()?];
    let _gyro = [float()?, float()?, float()?];
    // The last field may be followed by the colour codes of the log.
    let mut int = || {
        let field = fields.next()?;
        let end = field.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(field.len());
        field[..end].parse::<i32>().ok()
    };
    let valid = int()? != 0;
    let _gyro_valid = int()?;
    Some(Record { ms, accel, valid, recorded: int()? })
}
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let [_, path] = args.as_slice() else {
        eprintln!("Usage: raise_trace_replay <monitor-log>");
        return ExitCode::from(2);
    };
    let Ok(log) = std::fs::read(path) else { return ExitCode::from(2) };
    let mut detector = RaiseDetector::default();
    let mut previous_ms = None;
    println!("ms,accel_x,accel_y,accel_z,recorded_raised,replayed_raised");
    for line in String::from_utf8_lossy(&log).lines() {
        let Some((_, record)) = line.split_once("raise_trace,") else { continue };
        let record = parse(record).filter(|r| previous_ms.is_none_or(|ms| r.ms > ms));
        let Some(Record { ms, accel: [x, y, z], valid, recorded }) = record else {
            eprintln!("Malformed or non-monotonic trace; split logs at reboot.");
            return ExitCode::FAILURE;
        };
        previous_ms = Some(ms);
        let raised = detector.update(ms, x, y, z, valid) as i32;
        println!("{ms},{x:.4},{y:.4},{z:.4},{recorded},{raised}");
    }
    if previous_ms.is_none() {
        eprintln!("No raise_trace records found.");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
