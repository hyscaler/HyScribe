// SPDX-License-Identifier: AGPL-3.0-or-later

use std::hint::black_box;
use std::sync::Mutex;

use super::*;

fn us(ran: u64, wall: u64) -> Times {
    Times {
        ran: Duration::from_micros(ran),
        wall: Duration::from_micros(wall),
    }
}

/// Clocks the test moves, counting the readings of the CPU clock.
#[derive(Default)]
struct Held(Mutex<(Times, u32)>);

impl Held {
    fn pass(&self, ran: u64, wall: u64) {
        self.0.lock().unwrap().0 += us(ran, wall);
    }

    fn readings(&self) -> u32 {
        self.0.lock().unwrap().1
    }
}

impl Clock for Held {
    fn wall(&self) -> Duration {
        self.0.lock().unwrap().0.wall
    }

    fn ran(&self) -> Duration {
        let mut held = self.0.lock().unwrap();
        held.1 += 1;
        held.0.ran
    }
}

fn held() -> (Arc<Held>, Meter) {
    let held = Arc::new(Held::default());
    let clock: Arc<dyn Clock> = held.clone();
    (held, Meter::new(&clock))
}

#[test]
fn times_are_kept_apart() {
    assert_eq!(us(50, 500).less(us(20, 100)), us(30, 400));
    assert_eq!(us(50, 500).less(us(60, 600)), us(0, 0));
    assert_eq!(us(50, 500).min(us(20, 900)), us(20, 500));
    assert_eq!(us(20, 900).min(us(50, 500)), us(20, 500));
    let mut sum = us(1, 2);
    sum += us(10, 20);
    assert_eq!(sum, us(11, 22));
    assert_eq!(
        us(50, 500).allow(us(40, 490), Duration::from_micros(100)),
        us(140, 590)
    );
    assert_eq!(
        us(200, 500).allow(us(40, 490), Duration::from_micros(100)),
        us(200, 590)
    );
    assert_eq!(
        us(50, 700).allow(us(40, 490), Duration::from_micros(100)),
        us(140, 700)
    );
}

/// A span of at most 50 microseconds is counted as run in full, without
/// a reading: a thread kept waiting in it is charged that little.
#[test]
fn a_fine_span_costs_no_reading() {
    let (clock, mut meter) = held();
    meter.begin();
    clock.pass(0, 50);
    assert_eq!(meter.finish(), us(50, 50));
    // The reading made with the meter still serves 50 microseconds on.
    meter.begin();
    clock.pass(7, 50);
    assert_eq!(meter.finish(), us(50, 50));
    assert_eq!(clock.readings(), 1);
}

/// A longer span is counted as the thread ran in it: a thread kept
/// waiting 60 ms that ran 2 of them used 2.
#[test]
fn a_longer_span_is_what_the_thread_ran() {
    let (clock, mut meter) = held();
    meter.begin();
    clock.pass(2_000, 60_000);
    assert_eq!(
        meter.check(),
        (us(2_000, 60_000), Duration::from_millis(60))
    );
    assert_eq!(clock.readings(), 2);
    clock.pass(30_000, 30_000);
    assert_eq!(
        meter.check(),
        (us(32_000, 90_000), Duration::from_millis(90))
    );
    clock.pass(51, 51);
    assert_eq!(meter.finish(), us(32_051, 90_051));
    assert_eq!(clock.readings(), 4);
    // The next call starts from nothing, at its own beginning.
    clock.pass(9_000, 9_000);
    meter.begin();
    clock.pass(40, 40);
    assert_eq!(meter.check(), (us(40, 40), Duration::from_micros(40)));
}

/// The host's time is left out on both clocks, and what the thread ran in
/// a host call is not counted into the guest's next span.
#[test]
fn host_calls_are_not_the_guest_s() {
    let (clock, mut meter) = held();
    meter.begin();
    clock.pass(10, 10);
    meter.host_entered();
    clock.pass(8_000, 10_000);
    meter.host_left();
    assert_eq!(clock.readings(), 2);
    clock.pass(1_000, 60_000);
    meter.host_entered();
    assert_eq!(clock.readings(), 3);
    // A host call of 50 microseconds leaves the reading fresh.
    clock.pass(50, 50);
    meter.host_left();
    assert_eq!(clock.readings(), 3);
    clock.pass(100, 100);
    assert_eq!(meter.finish(), us(1_110, 60_110));
    assert_eq!(meter.check().1, Duration::from_micros(70_160));
}

/// A reading is one thread's: another thread takes its own, however fresh.
#[test]
fn a_reading_serves_its_own_thread_only() {
    let (clock, meter) = held();
    let mut meter = std::thread::spawn(move || meter).join().unwrap();
    meter.begin();
    assert_eq!(clock.readings(), 1);
    let mut meter = std::thread::spawn(move || {
        meter.begin();
        meter
    })
    .join()
    .unwrap();
    assert_eq!(clock.readings(), 2);
    meter.begin();
    assert_eq!(clock.readings(), 3);
}

#[test]
fn a_thread_that_works_runs() {
    let clock = machine();
    let (began, wall) = (clock.ran(), clock.wall());
    let mut n = 0u64;
    let mut ran = Duration::ZERO;
    // A machine that keeps the thread waiting only makes this longer.
    while ran < Duration::from_millis(5) && clock.wall() < wall + Duration::from_secs(60) {
        n = black_box(n.wrapping_add(1));
        ran = clock.ran().saturating_sub(began);
    }
    assert!(ran >= Duration::from_millis(5), "{ran:?}");
    assert!(clock.wall() - wall >= Duration::from_millis(4));
}

/// A sleeping thread is one the machine does not run: only wall time passes.
#[cfg(unix)]
#[test]
fn a_thread_that_waits_does_not_run() {
    // Wall time stands in there.
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    if *TRANSLATED {
        return;
    }
    let clock = machine();
    let (began, wall) = (clock.ran(), clock.wall());
    std::thread::sleep(Duration::from_millis(100));
    assert!(clock.wall() - wall >= Duration::from_millis(100));
    let ran = clock.ran() - began;
    assert!(ran < Duration::from_millis(50), "{ran:?}");
}

/// What a call used is read in a host call, and the database's time on a
/// statement is charged to it, run and wall alike (ADR 0025).
#[test]
fn a_statement_s_time_is_charged_to_the_call() {
    let (held, mut meter) = held();
    meter.begin();
    held.pass(30, 30);
    meter.host_entered();
    assert_eq!(meter.used(), us(30, 30));
    held.pass(0, 1_000);
    assert_eq!(meter.wall(), Duration::from_micros(1_030));
    meter.charge(us(1_000, 1_000));
    meter.host_left();
    assert_eq!(meter.finish(), us(1_030, 1_030));
}
