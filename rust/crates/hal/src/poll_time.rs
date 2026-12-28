//! The longest poll of a task, which is how long it held up the others on its executor. Only for the self-test and
//! for `DEBUG_MEMORY`. It contains the time of threads and interrupts with a higher priority.
use crate::{sync::Critical, time::now_us};
use alloc::vec::Vec;
use core::{
    future::poll_fn,
    pin::pin,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

const MAX_TASKS: usize = 16;
static ENABLED: AtomicBool = AtomicBool::new(false);
static LONGEST: Critical<[Option<(&str, u32)>; MAX_TASKS]> = Critical::new([None; MAX_TASKS]);

/// Call it before the tasks start.
pub fn enable() {
    ENABLED.store(true, Relaxed);
}
/// Runs `task` and watches its polls. Fine to use in every build.
pub async fn measured<F: Future>(name: &'static str, task: F) -> F::Output {
    if !ENABLED.load(Relaxed) {
        return task.await;
    }
    let mut task = pin!(task);
    let mut longest = 0;
    poll_fn(|cx| {
        let start = now_us();
        let result = task.as_mut().poll(cx);
        let us = (now_us() - start) as u32;
        if us > longest {
            longest = us;
            note(name, us);
        }
        result
    })
    .await
}
fn note(name: &'static str, us: u32) {
    LONGEST.with(|all| {
        let same = all.iter().position(|slot| slot.is_none_or(|(other, _)| other == name));
        if let Some(at) = same {
            let before = all[at].map_or(0, |(_, us)| us);
            all[at] = Some((name, us.max(before)));
        }
    });
}
/// The tasks that have run, with their longest poll in us since the start.
pub fn longest() -> Vec<(&'static str, u32)> {
    LONGEST.get().into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fake, time};

    #[test]
    fn keeps_the_longest_poll() {
        let _g = fake::start();
        enable();
        let work = |name| {
            measured(name, async {
                for us in [30, 200, 10] {
                    time::delay_us(us);
                    time::delay_ticks(5).await;
                }
            })
        };
        fake::exec::spawn(work("a"));
        fake::exec::spawn(measured("b", async { time::delay_us(7) }));
        fake::exec::run_for_ms(100);
        assert_eq!(longest(), [("a", 200), ("b", 7)]);
    }
}
