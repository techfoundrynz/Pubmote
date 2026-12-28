use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_hal::{
    EspErr, Exec, MAX_STARTING, exec, fake,
    time::{Periodic, delay_ticks, now_us},
};
use std::{cell::RefCell, rc::Rc, vec::Vec};

fn log() -> (Rc<RefCell<Vec<i64>>>, Rc<RefCell<Vec<i64>>>) {
    let log = Rc::<RefCell<Vec<i64>>>::default();
    (log.clone(), log)
}

#[test]
fn delay_ends_on_a_tick() {
    let _g = fake::start();
    fake::time::set_us(1700);
    let (log, seen) = log();
    fake::exec::spawn(async move {
        loop {
            delay_ticks(20).await;
            log.borrow_mut().push(now_us());
        }
    });
    fake::exec::run_for_ms(61);
    assert_eq!(*seen.borrow(), [21_000, 41_000, 61_000]);
}
#[test]
fn periodic_catches_up() {
    let _g = fake::start();
    let (log, seen) = log();
    fake::exec::spawn(async move {
        let mut periodic = Periodic::new(10);
        for work in [0, 25, 0, 0, 0] {
            fake::time::advance_ms(work);
            let waited = periodic.wait().await;
            log.borrow_mut().extend([now_us() / 1000, waited as i64]);
        }
    });
    fake::exec::run_for_ms(100);
    assert_eq!(*seen.borrow(), [10, 1, 35, 0, 35, 0, 40, 1, 50, 1]);
    assert_eq!(fake::exec::task_count(), 0);
}
#[test]
fn tasks_talk_and_time_out() {
    let _g = fake::start();
    let channel: &'static Channel<CriticalSectionRawMutex, u32, 2> = Box::leak(Box::new(Channel::new()));
    fake::exec::spawn(async {
        delay_ticks(30).await;
        channel.send(7).await;
    });
    fake::exec::block_on(async {
        assert!(with_timeout(Duration::from_millis(10), channel.receive()).await.is_err());
        assert_eq!(now_us(), 10_000);
        assert_eq!(channel.receive().await, 7);
        assert_eq!(now_us(), 30_000);
        assert_eq!(exec::on_worker(|| 5).await, 5);
        assert_eq!(exec::run_blocking(c"job", 4096, || 6).await, Ok(6));
    });
}
#[test]
#[should_panic(expected = "every task waits")]
fn a_deadlock_is_reported() {
    let _g = fake::start();
    let signal = Signal::<CriticalSectionRawMutex, ()>::new();
    fake::exec::block_on(signal.wait());
}
/// The simulator's mode: threads and the real clock.
#[test]
fn real_executors() {
    let _g = fake::start();
    fake::time::use_real_clock();
    assert!(exec::spawn(Exec::System, async {}).is_err());
    static REPLY: Channel<CriticalSectionRawMutex, String, 4> = Channel::new();
    let name = || std::thread::current().name().unwrap().to_string();
    for exec in [Exec::Worker, Exec::System] {
        exec::start(exec, |_| ()).unwrap();
    }
    exec::spawn(Exec::System, async move {
        delay_ticks(5).await;
        REPLY.send(name()).await;
        REPLY.send(exec::on_worker(name).await).await;
        REPLY.send(exec::run_blocking(c"job", 4096, name).await.unwrap()).await;
    })
    .unwrap();
    let get = || exec::block_on(with_timeout(Duration::from_secs(5), REPLY.receive())).unwrap();
    assert_eq!([get(), get(), get()], ["system", "worker", "job"]);
}
#[test]
fn many_tasks_can_wait_for_their_executor() {
    let _g = fake::start();
    let spawn = || exec::spawn_local(Exec::System, || async {});
    for _ in 0..2 {
        for _ in 0..MAX_STARTING {
            spawn().unwrap();
        }
        assert_eq!(spawn(), Err(EspErr::NO_MEM));
        fake::exec::run_until_idle();
    }
}
