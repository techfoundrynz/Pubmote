//! The movement of the dials on the Stats screen.
use pm_core::gauge::Gauge;

/// 20 samples a second.
const SAMPLE_US: i64 = 50_000;

struct Ride {
    gauge: Gauge,
    now_us: i64,
}
impl Ride {
    fn at(utilization: u8, speed: f32) -> Self {
        let mut ride = Ride { gauge: Gauge::NEW, now_us: 7_000_000 };
        ride.sample(utilization, speed);
        ride
    }
    fn sample(&mut self, utilization: u8, speed: f32) -> Gauge {
        self.now_us += SAMPLE_US;
        self.gauge.update(utilization, speed, false, self.now_us);
        self.gauge
    }
}

#[test]
fn the_first_sample_shows_as_it_is() {
    let gauge = Ride::at(63, 21.4).gauge;
    assert_eq!((gauge.utilization, gauge.speed, gauge.shown_speed), (63.0, 21.4, 21.4));
}

#[test]
fn utilization_shows_each_peak_at_once_and_eases_out() {
    let mut ride = Ride::at(10, 0.0);
    assert_eq!(ride.sample(95, 0.0).utilization, 95.0); // A single sample is enough.
    let mut last = 95.0;
    for _ in 0..4 {
        let now = ride.sample(10, 0.0).utilization;
        assert!(now < last && now > 10.0);
        last = now;
    }
    // 200 ms: 1/e of the way is left.
    assert!((last - (10.0 + 85.0 * 0.3679)).abs() < 0.1, "{last}");
    // A new peak on the way down.
    assert_eq!(ride.sample(80, 0.0).utilization, 80.0);
    for _ in 0..40 {
        ride.sample(1, 0.0); // Noise at rest.
    }
    assert!(ride.gauge.utilization < 0.1);
}

#[test]
fn speed_follows_both_ways_within_a_quarter_of_a_second() {
    let mut ride = Ride::at(0, 20.0);
    for to in [30.0, 20.0] {
        for _ in 0..5 {
            ride.sample(0, to);
        }
        assert!((ride.gauge.speed - to).abs() < 0.5, "{}", ride.gauge.speed);
    }
}

#[test]
fn jitter_does_not_change_the_text() {
    let mut ride = Ride::at(0, 25.0);
    for i in 0..200 {
        let speed = if i % 2 == 0 { 25.6 } else { 24.4 };
        assert_eq!(ride.sample(0, speed).shown_speed, 25.0);
    }
    let mut parked = Ride::at(0, 0.0);
    for i in 0..200 {
        let gauge = parked.sample(1, if i % 2 == 0 { 0.4 } else { 0.0 });
        assert_eq!((gauge.speed, gauge.shown_speed, gauge.utilization), (0.0, 0.0, 0.0));
    }
}

#[test]
fn small_steps_of_the_text_wait_and_large_ones_do_not() {
    let mut ride = Ride::at(0, 20.0);
    let mut changes = Vec::new();
    let mut shown = 20.0;
    // One km/h faster each 100 ms.
    for i in 1..=60 {
        let now = ride.sample(0, 20.0 + i as f32 * 0.5).shown_speed;
        if now != shown {
            changes.push(ride.now_us);
            shown = now;
        }
    }
    assert!(changes.len() > 10);
    assert!(changes.windows(2).all(|pair| pair[1] - pair[0] >= 175_000), "{changes:?}");
    // Braking hard shows with the next sample.
    assert!(ride.sample(0, 5.0).shown_speed < shown - 3.0);
}

#[test]
fn the_text_ends_at_the_real_speed() {
    for (from, to) in [(30.0, 0.0), (5.0, 0.0), (0.0, 9.6), (12.0, 9.2), (9.2, 12.0), (0.0, 45.0)] {
        let mut ride = Ride::at(0, from);
        for _ in 0..40 {
            ride.sample(0, to);
        }
        let shown = ride.gauge.shown_speed;
        let digit: f32 = if to >= 10.0 { 1.0 } else { 0.1 };
        assert!((shown - to).abs() < digit * 0.76, "{from} to {to}: {shown}");
        assert!(to != 0.0 || shown == 0.0);
    }
}

#[test]
fn the_text_is_in_the_unit_of_the_user() {
    let mut gauge = Gauge::NEW;
    gauge.update(0, 40.0, true, 1);
    assert!((gauge.shown_speed - 24.85).abs() < 0.01);
    for i in 1..40 {
        gauge.update(0, 80.0, true, i * SAMPLE_US);
    }
    assert!((gauge.shown_speed - 49.71).abs() < 0.76);
    assert!((gauge.speed - 80.0).abs() < 0.01); // The dial has its scale in km/h.
}
