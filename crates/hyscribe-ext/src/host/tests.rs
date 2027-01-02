// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::limits::bounded;
use crate::{Superglobals, call_deadline};
use std::sync::atomic::AtomicU64;
use std::time::Instant;

#[derive(Default)]
struct Manual(AtomicU64);

impl Clock for Manual {
    fn wall(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::Relaxed))
    }

    fn ran(&self) -> Duration {
        self.wall()
    }
}

fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

fn candidate(host: &Host, clock: &Arc<Manual>) -> Store<State> {
    let clock: Arc<dyn Clock> = clock.clone();
    let mut store = State::store(
        &host.engine,
        (&Arc::default(), &Arc::from("shop")),
        Phase::Init,
        DEFAULT.memory(),
        &clock,
    );
    begin(&mut store, bounded(ms(500)));
    let sent = Superglobals {
        server: vec![("REMOTE_ADDR".into(), b"192.0.2.1".to_vec())],
        ..Superglobals::default()
    };
    store.data_mut().long_call = Call::new(&host.long_calls, &sent);
    store
}

#[test]
fn a_check_cannot_revive_a_spent_call() -> Result<(), Fault> {
    let host = Host::new()?;
    let clock = Arc::new(Manual::default());
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    clock.0.store(500, Ordering::Relaxed);
    state.meter.host_entered();
    let expired = state.deadline(true).unwrap_err();
    assert_eq!(classify(&expired, state).1, Fault::Timeout);
    assert_eq!(state.budget, bounded(ms(500)));
    assert!(host.long_calls.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn starting_the_handler_counts_time_already_run() -> Result<(), Fault> {
    let host = Host::new()?;
    let clock = Arc::new(Manual::default());
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    state.budget = bounded(ms(50));
    clock.0.store(50, Ordering::Relaxed);
    let expired = state.handler_deadline(true).unwrap_err();
    assert_eq!(classify(&expired, state).1, Fault::Timeout);
    assert_eq!(state.meter.spent().ran, ms(50));
    assert!(host.long_calls.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn waiting_in_the_host_cannot_extend_the_nonce_check() -> Result<(), Fault> {
    let host = Host::new()?;
    let clock = Arc::new(Manual::default());
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    state.meter.host_entered();
    clock.0.store(499, Ordering::Relaxed);
    assert_eq!(state.time_left(), ms(1));
    clock.0.store(500, Ordering::Relaxed);
    let expired = state.deadline(true).unwrap_err();
    assert_eq!(classify(&expired, state).1, Fault::Stalled);
    assert!(host.long_calls.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn a_refused_call_goes_on_as_an_ordinary_call() -> Result<(), Fault> {
    let host = Host::new()?;
    let clock = Arc::new(Manual::default());
    let mut first = candidate(&host, &clock);
    assert_eq!(first.data_mut().deadline(true).unwrap(), 2000);
    let mut second = candidate(&host, &clock);
    let state = second.data_mut();
    assert_eq!(state.deadline(true).unwrap(), 500);
    assert!(state.long_call.is_none());
    assert!(state.wait().is_none());
    // Host waits no longer count against a refused call: it runs on its
    // ordinary budget even past 500 ms of wall time.
    state.meter.host_entered();
    clock.0.store(600, Ordering::Relaxed);
    assert!(state.within_call().is_ok());
    assert_eq!(state.time_left(), ms(500));
    assert_eq!(state.deadline(false).unwrap(), 500);
    drop(first);
    assert_eq!(state.deadline(true).unwrap(), 500);
    assert!(host.long_calls.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn after_commit_grants_grace_once_when_out_of_time() -> Result<(), Fault> {
    let host = Host::new()?;
    let clock = Arc::new(Manual::default());
    // Ordinary calls never enter post-commit grace.
    let mut ordinary = candidate(&host, &clock);
    ordinary.data_mut().long_call = None;
    ordinary.data_mut().meter.host_entered();
    clock.0.store(2100, Ordering::Relaxed);
    ordinary.data_mut().after_commit();
    assert!(!ordinary.data().in_post_commit());

    // A longer call that is still in time gets no grace; past its wall limit
    // it gets POST_COMMIT once.
    clock.0.store(0, Ordering::Relaxed);
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    assert_eq!(state.deadline(true).unwrap(), 2000);
    state.meter.host_entered();
    clock.0.store(1000, Ordering::Relaxed);
    state.after_commit();
    assert!(!state.in_post_commit());
    assert_eq!(state.deadline(false).unwrap(), 1000);
    clock.0.store(2050, Ordering::Relaxed);
    state.after_commit();
    assert!(state.in_post_commit());
    assert_eq!(state.time_left(), POST_COMMIT);
    assert_eq!(state.deadline(false).unwrap(), 100);
    clock.0.store(2150, Ordering::Relaxed);
    assert!(state.within_call().is_err());
    state.after_commit();
    assert_eq!(state.time_left(), Duration::ZERO);
    assert!(state.within_call().is_err());
    drop(store);

    // Exhausting the request budget raises `whole` as well as `budget`.
    clock.0.store(0, Ordering::Relaxed);
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    state.whole = bounded(ms(500));
    assert_eq!(state.deadline(true).unwrap(), 500);
    state.meter.host_entered();
    state.meter.charge(Times {
        ran: ms(500),
        wall: ms(500),
    });
    clock.0.store(600, Ordering::Relaxed);
    state.after_commit();
    assert!(state.in_post_commit());
    assert_eq!(state.time_left(), POST_COMMIT);
    assert_eq!(state.deadline(false).unwrap(), 100);
    drop(store);

    // Exhausting the call's own budget while `whole` still has room raises
    // `budget` on both clocks.
    clock.0.store(0, Ordering::Relaxed);
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    state.whole = bounded(ms(2000));
    state.meter.host_entered();
    state.meter.charge(Times {
        ran: ms(500),
        wall: ms(500),
    });
    clock.0.store(520, Ordering::Relaxed);
    state.after_commit();
    assert!(state.in_post_commit());
    assert_eq!(state.time_left(), POST_COMMIT);
    // A pre-check call granted grace cannot promote to 2 seconds.
    assert_eq!(state.deadline(true).unwrap(), 100);
    assert!(host.long_calls.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn both_clocks_keep_the_time_before_the_check() -> Result<(), Fault> {
    let host = Host::new()?;
    let clock = Arc::new(Manual::default());
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    clock.0.store(499, Ordering::Relaxed);
    state.meter.host_entered();
    assert_eq!(state.time_left(), ms(1));
    assert_eq!(state.deadline(true).unwrap(), 1501);
    assert_eq!(
        state.budget,
        Times {
            ran: ms(2000),
            wall: ms(2000)
        }
    );
    assert_eq!(state.meter.spent().ran, ms(499));
    assert_eq!(state.deadline(false).unwrap(), 1501);
    assert_eq!(state.time_left(), ms(1501));
    clock.0.store(700, Ordering::Relaxed);
    state.meter.charge(Times {
        ran: ms(100),
        wall: ms(100),
    });
    assert_eq!(state.time_left(), ms(1300));
    let before = Instant::now();
    let wait = state.wait().unwrap();
    let until = call_deadline().unwrap();
    assert!(until >= before + ms(1300) && until <= Instant::now() + ms(1300));
    drop(wait);
    assert_eq!(call_deadline(), None);
    state.meter.host_left();
    clock.0.store(1999, Ordering::Relaxed);
    assert_eq!(state.left(), 1);
    clock.0.store(2000, Ordering::Relaxed);
    assert_eq!(state.left(), 0);
    let expired = state.within_call().unwrap_err();
    assert_eq!(classify(&expired, state).1, Fault::Stalled);
    Ok(())
}

#[test]
fn the_request_may_have_less_than_two_seconds_left() -> Result<(), Fault> {
    let host = Host::new()?;
    let clock = Arc::new(Manual::default());
    let mut store = candidate(&host, &clock);
    let state = store.data_mut();
    state.whole = bounded(ms(2000));
    let earlier = crate::clock::Spent::default();
    earlier.add(Times {
        ran: ms(120),
        wall: ms(120),
    });
    state.meter.adds_to(earlier);
    assert_eq!(state.deadline(true).unwrap(), 1880);
    assert_eq!(state.time_left(), ms(1880));
    Ok(())
}

/// A ticker woken late catches up with the clock.
#[test]
fn the_epoch_keeps_time_when_its_ticker_wakes_late() -> wasmtime::Result<()> {
    // A module of one empty function, `f`, which looks at the epoch on entry.
    let wasm = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\
        \x07\x05\x01\x01f\0\0\x0a\x04\x01\x02\0\x0b";
    let engine = Engine::new(Config::new().epoch_interruption(true))?;
    let module = wasmtime::Module::new(&engine, wasm)?;
    let mut store = Store::new(&engine, ());
    store.set_epoch_deadline(20);
    let instance = wasmtime::Instance::new(&mut store, &module, &[])?;
    let call = instance.get_typed_func::<(), ()>(&mut store, "f")?;
    assert_eq!(advance(&engine, 0, Duration::from_micros(19_900)), 19);
    call.call(&mut store, ())?;
    assert_eq!(advance(&engine, 19, Duration::from_micros(19_950)), 19);
    call.call(&mut store, ())?;
    assert_eq!(advance(&engine, 19, ms(90)), 90);
    let late = call.call(&mut store, ()).unwrap_err();
    assert_eq!(late.downcast_ref(), Some(&Trap::Interrupt));
    Ok(())
}
