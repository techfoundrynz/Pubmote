use pm_core::imu::level::{LevelFinder, Pose, tilt_degrees};

fn hold(finder: &mut LevelFinder, reading: [f32; 3], samples: usize) -> Pose {
    (0..samples).map(|_| finder.sample(reading)).last().unwrap()
}

#[test]
fn a_remote_that_lies_still_gives_its_level() {
    let mut finder = LevelFinder::new(false);
    assert_eq!(hold(&mut finder, [0.05, -0.02, 1.01], 9), Pose::Moving);
    assert_eq!(finder.offsets(), None);
    // The noise of the sensor averages out.
    for i in 0..10 {
        let noise = if i % 2 == 0 { 0.01 } else { -0.01 };
        finder.sample([0.05 + noise, -0.02 - noise, 1.01]);
    }
    let [x, y, z] = finder.offsets().unwrap();
    assert!((x - 0.05).abs() < 0.001 && (y + 0.02).abs() < 0.001 && (z - 0.01).abs() < 0.001, "{x} {y} {z}");
}

#[test]
fn a_chip_that_is_upside_down_gives_its_level_too() {
    let mut finder = LevelFinder::new(true);
    assert_eq!(hold(&mut finder, [0.0, 0.0, 1.0], 10), Pose::FaceDown);
    assert_eq!(hold(&mut finder, [0.1, 0.0, -0.98], 10), Pose::Flat);
    let [x, y, z] = finder.offsets().unwrap();
    assert!((x - 0.1).abs() < 0.001 && y == 0.0 && (z - 0.02).abs() < 0.001);
}

#[test]
fn nothing_else_counts_as_level() {
    let mut finder = LevelFinder::new(false);
    assert_eq!(hold(&mut finder, [0.5, 0.0, 0.866], 20), Pose::Tilted);
    assert_eq!(hold(&mut finder, [0.0, 0.0, -1.0], 20), Pose::FaceDown);
    // A sensor with a wrong scale
    assert_eq!(hold(&mut finder, [0.0, 0.0, 0.6], 20), Pose::Moving);
    for i in 0..20 {
        assert_eq!(finder.sample([0.05 * (i % 3) as f32, 0.0, 1.0]), Pose::Moving);
    }
    assert_eq!(finder.offsets(), None);
}

/// The press moves the remote a little.
#[test]
fn a_press_still_gets_the_level_from_just_before() {
    let mut finder = LevelFinder::new(false);
    hold(&mut finder, [0.02, 0.0, 1.0], 10);
    let level = finder.offsets().unwrap();
    for i in 0..14 {
        assert_eq!(finder.sample([0.1 * ((i + 1) % 2) as f32, 0.0, 1.0]), Pose::Moving);
        assert_eq!(finder.offsets(), Some(level));
    }
    finder.sample([0.1, 0.0, 1.0]);
    assert_eq!(finder.offsets(), None);
    hold(&mut finder, [0.02, 0.0, 1.0], 10);
    assert_eq!(finder.sample([0.3, 0.0, 1.0]), Pose::Tilted);
    assert_eq!(finder.offsets(), None, "tilted is no press");
}

#[test]
fn the_angle_of_the_screen() {
    for (reading, degrees) in [([0.0, 0.0, 1.0], 0.0), ([0.5, 0.0, 0.866], 30.0), ([0.0, 0.0, -1.0], 180.0)] {
        assert!((tilt_degrees(reading) - degrees).abs() < 0.1, "{reading:?}");
    }
}
