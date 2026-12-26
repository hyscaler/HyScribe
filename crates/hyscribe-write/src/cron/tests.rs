// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use hyscribe_db::Connection;

use crate::cron::jobs::tests::{cron, missed, transients, trash};
use crate::posts::tests::{act, check};
use crate::tests::{ONE_AT_A_TIME, admin, fails_at_each_step, rolled_back, text, writer};

const NOW: i64 = 1_000_000;

fn event(args: Value) -> Value {
    Value::Array(vec![
        (name("schedule"), Value::Bool(false)),
        (name("args"), args),
    ])
}

/// A timestamp's entry with one event of each `(hook, args)`.
fn at(stamp: Key, events: &[(&str, Option<u64>)]) -> (Key, Value) {
    let hooks = events
        .iter()
        .map(|&(hook, post)| {
            let args = args(post);
            (name(hook), Value::Array(vec![(key(&args), event(args))]))
        })
        .collect();
    (stamp, Value::Array(hooks))
}

/// Whether [`add`] scheduled the event.
fn added(crons: &mut Crons, times: (i64, i64), hook: &str, post: Option<u64>) -> bool {
    let before = crons.clone();
    add(crons, times, hook, &args(post));
    *crons != before
}

#[test]
fn events_join_their_timestamp_and_the_list_stays_sorted() {
    let mut crons = vec![
        at(Key::Int(NOW + 5000), &[("other", None)]),
        at(Key::Int(NOW + 9000), &[("other", None)]),
    ];
    assert!(added(&mut crons, (NOW, NOW + 5000), "do_pings", None));
    assert!(added(
        &mut crons,
        (NOW, NOW + 7000),
        "publish_future_post",
        Some(7)
    ));
    let expected = vec![
        at(Key::Int(NOW + 5000), &[("other", None), ("do_pings", None)]),
        at(Key::Int(NOW + 7000), &[("publish_future_post", Some(7))]),
        at(Key::Int(NOW + 9000), &[("other", None)]),
    ];
    assert_eq!(crons, expected);
    // A timestamp whose entry is not an array gets one.
    let mut broken = vec![(Key::Int(NOW + 5000), Value::String(b"broken".to_vec()))];
    assert!(added(&mut broken, (NOW, NOW + 5000), "do_pings", None));
    assert_eq!(broken, [at(Key::Int(NOW + 5000), &[("do_pings", None)])]);
}

#[test]
fn an_event_due_within_ten_minutes_of_the_same_is_a_duplicate() {
    let mut crons = vec![
        at(Key::String(b"x".to_vec()), &[]),
        (Key::Int(NOW - 100), Value::String(b"broken".to_vec())),
        at(Key::Int(NOW + 100), &[("do_pings", None)]),
    ];
    let before = crons.clone();
    assert!(!added(&mut crons, (NOW, NOW), "do_pings", None));
    assert!(!added(&mut crons, (NOW, NOW - 300), "do_pings", None));
    assert_eq!(crons, before);
    // Ten minutes and a second apart, and after a later timestamp.
    let mut later = vec![at(Key::Int(NOW + 2000), &[("do_pings", None)])];
    assert!(added(&mut later, (NOW, NOW + 2601), "do_pings", None));
    assert!(added(&mut later, (NOW, NOW + 1399), "do_pings", None));
    assert!(!added(&mut later, (NOW, NOW + 1400), "do_pings", None));
    assert!(!added(&mut later, (NOW, NOW + 2600), "do_pings", None));
    let mut none = vec![at(Key::Int(NOW + 601), &[("do_pings", None)])];
    assert!(added(&mut none, (NOW, NOW), "do_pings", None));
    let mut past = vec![at(Key::Int(NOW + 600), &[("do_pings", None)])];
    assert!(!added(&mut past, (NOW, NOW - 5000), "do_pings", None));
    let mut wide = vec![at(Key::Int(NOW - 5000), &[("do_pings", None)])];
    assert!(!added(&mut wide, (NOW, NOW + 599), "do_pings", None));
}

#[test]
fn removing_an_event_drops_what_it_leaves_empty() {
    let mut crons = vec![
        at(
            Key::Int(1),
            &[("publish_future_post", Some(7)), ("other", None)],
        ),
        at(Key::Int(2), &[("publish_future_post", Some(7))]),
        at(Key::Int(3), &[("publish_future_post", Some(8))]),
        (Key::Int(4), Value::String(b"broken".to_vec())),
    ];
    let mut both = at(Key::Int(5), &[("publish_future_post", Some(7))]);
    if let Value::Array(hooks) = &mut both.1
        && let Some((_, Value::Array(events))) = hooks.first_mut()
    {
        let args = args(Some(8));
        events.push((key(&args), event(args)));
    }
    crons.push(both);
    let removed = remove(
        &mut crons,
        None,
        "publish_future_post",
        &key(&args(Some(7))),
    );
    assert_eq!(removed, 3);
    let expected = vec![
        at(Key::Int(1), &[("other", None)]),
        at(Key::Int(3), &[("publish_future_post", Some(8))]),
        (Key::Int(4), Value::String(b"broken".to_vec())),
        at(Key::Int(5), &[("publish_future_post", Some(8))]),
    ];
    assert_eq!(crons, expected);
    let removed = remove(
        &mut crons,
        None,
        "publish_future_post",
        &key(&args(Some(7))),
    );
    assert_eq!(removed, 0);
}

#[test]
fn keys_are_those_of_php_arguments() {
    let Key::String(none) = key(&args(None)) else {
        panic!("a string key");
    };
    assert_eq!(none, b"40cd750bba9870f18aada2478b24840a");
    let Key::String(post) = key(&args(Some(900))) else {
        panic!("a string key");
    };
    assert_eq!(post, b"f3dd847b0fa5d985c704d7471d9bdbf1");
}

#[test]
fn the_duplicate_window_has_php_bounds() {
    // Due within ten minutes, the window starts at 0; past that, ten minutes back.
    let mut near = vec![at(Key::Int(NOW - 1), &[("do_pings", None)])];
    assert!(added(&mut near, (NOW, NOW + 600), "do_pings", None));
    let mut edge = vec![at(Key::Int(NOW + 4400), &[("do_pings", None)])];
    assert!(!added(&mut edge, (NOW, NOW + 5000), "do_pings", None));
}

#[test]
fn removing_leaves_other_hooks_with_the_same_arguments() {
    let mut crons = vec![at(
        Key::Int(1),
        &[("publish_future_post", Some(7)), ("other", Some(7))],
    )];
    let removed = remove(
        &mut crons,
        None,
        "publish_future_post",
        &key(&args(Some(7))),
    );
    assert_eq!(removed, 1);
    assert_eq!(crons, [at(Key::Int(1), &[("other", Some(7))])]);
}

/// A recurring event of `job` at `at`, without arguments.
fn recurring(job: Job, at: i64, every: (&'static str, i64)) -> Event {
    let (args, recurrence) = (args(None), Some((every.0.to_string(), every.1)));
    Event {
        at,
        hook: Hook::Core(job),
        args,
        recurrence,
    }
}

#[test]
fn a_recurring_event_moves_to_its_next_step_after_now() {
    let mut crons = Vec::new();
    // Due before now: the step after now; due at or after now: an interval on.
    reschedule(
        &mut crons,
        NOW,
        &recurring(Job::ScheduledDelete, NOW - 100, ("hourly", 3_600)),
    );
    reschedule(
        &mut crons,
        NOW,
        &recurring(Job::AutoDraftDelete, NOW, ("daily", 86_400)),
    );
    reschedule(
        &mut crons,
        NOW,
        &recurring(Job::CleanupRequests, NOW + 5, ("daily", 86_400)),
    );
    let single = Event {
        recurrence: None,
        ..recurring(Job::ScheduledDelete, NOW, ("daily", 1))
    };
    reschedule(&mut crons, NOW, &single);
    let stamps: Vec<Key> = crons.iter().map(|(stamp, _)| stamp.clone()).collect();
    assert_eq!(stamps, [Key::Int(NOW + 3_500), Key::Int(NOW + 86_400)]);
    let event = crons[0]
        .1
        .get_path(&["wp_scheduled_delete", "40cd750bba9870f18aada2478b24840a"]);
    let expected = Value::Array(vec![
        (name("schedule"), Value::String(b"hourly".to_vec())),
        (name("args"), Value::Array(Vec::new())),
        (name("interval"), Value::Int(3_600)),
    ]);
    assert_eq!(event, Some(&expected));
    let daily = crons[1].1.as_array().unwrap();
    assert_eq!(daily[0].0, name("wp_scheduled_auto_draft_delete"));
    assert_eq!(
        daily[1].0,
        name("wp_privacy_personal_data_cleanup_requests")
    );
}

/// [`unschedule`] of `event`.
fn unschedule_event(crons: &mut Crons, event: &Event) {
    remove(crons, Some(event.at), event.hook.name(), &key(&event.args));
}

#[test]
fn unscheduling_takes_the_event_from_its_timestamp_only() {
    let mut crons = vec![
        at(
            Key::Int(1),
            &[("wp_scheduled_delete", None), ("other", None)],
        ),
        at(Key::Int(2), &[("wp_scheduled_delete", None)]),
        (Key::Int(3), Value::String(b"broken".to_vec())),
    ];
    // Other empty entries, which PHP only drops at the event's own place.
    crons.push(at(Key::Int(4), &[]));
    let extra = [
        (name("wp_scheduled_delete"), Value::String(b"x".to_vec())),
        (name("empty"), Value::Array(Vec::new())),
    ];
    if let Value::Array(hooks) = &mut crons[0].1 {
        hooks.extend(extra.clone());
    }
    let event = |at| recurring(Job::ScheduledDelete, at, ("daily", 86_400));
    unschedule_event(&mut crons, &event(1));
    unschedule_event(&mut crons, &event(3));
    let mut expected = vec![
        at(Key::Int(1), &[("other", None)]),
        at(Key::Int(2), &[("wp_scheduled_delete", None)]),
        (Key::Int(3), Value::String(b"broken".to_vec())),
        at(Key::Int(4), &[]),
    ];
    if let Value::Array(hooks) = &mut expected[0].1 {
        hooks.extend(extra);
    }
    assert_eq!(crons, expected);
    // A timestamp left empty goes, and another key of the hook stays.
    unschedule_event(&mut crons, &event(2));
    assert_eq!(crons.len(), 3);
    let mut two = vec![at(Key::Int(2), &[("publish_future_post", Some(7))])];
    let post = Event {
        args: args(Some(8)),
        recurrence: None,
        ..event(2)
    };
    let post = Event {
        hook: Hook::Core(Job::PublishFuturePost),
        ..post
    };
    unschedule_event(&mut two, &post);
    assert_eq!(two, [at(Key::Int(2), &[("publish_future_post", Some(7))])]);
}

#[test]
fn each_job_has_its_hook() {
    for job in Job::ALL {
        assert_eq!(Job::of(&name(job.hook())), Some(job));
    }
    assert_eq!(Job::of(&name("wp_version_check")), None);
}

/// An event's entry as PHP stores it.
fn stored(schedule: Value, args: Value) -> Value {
    Value::Array(vec![(name("schedule"), schedule), (name("args"), args)])
}

/// The hooks of a timestamp.
fn hooks(entries: Vec<(&str, Value)>) -> Value {
    let entries = entries
        .into_iter()
        .map(|(hook, events)| (name(hook), events));
    Value::Array(entries.collect())
}

/// One entry under the key of no arguments.
fn one(event: Value) -> Value {
    Value::Array(vec![(key(&args(None)), event)])
}

#[tokio::test]
async fn due_events_are_those_of_hooks_hyscribe_runs_in_php_s_order() {
    let daily = || text("daily");
    let none = || Value::Array(Vec::new());
    let crons = vec![
        (
            Key::Int(NOW - 10),
            hooks(vec![
                ("wp_version_check", one(stored(daily(), none()))),
                ("wp_scheduled_delete", one(stored(daily(), none()))),
                ("delete_expired_transients", Value::Int(1)),
                ("wp_scheduled_auto_draft_delete", one(Value::Int(1))),
                // A plugin's recurrence, or no arguments array: left for PHP.
                (
                    "wp_privacy_delete_old_export_files",
                    one(stored(text("often"), none())),
                ),
                (
                    "wp_privacy_personal_data_cleanup_requests",
                    one(stored(daily(), Value::Int(1))),
                ),
            ]),
        ),
        (Key::Int(NOW - 5), Value::Int(1)),
        (
            Key::Int(NOW),
            hooks(vec![(
                "publish_future_post",
                one(stored(text(""), args(Some(7)))),
            )]),
        ),
        (
            Key::Int(NOW + 1),
            hooks(vec![("wp_scheduled_delete", one(stored(daily(), none())))]),
        ),
    ];
    let mut later = crons.clone();
    later.insert(2, (Key::String(b"x".to_vec()), Value::Int(1)));
    let publish = Event {
        args: args(Some(7)),
        recurrence: None,
        ..recurring(Job::PublishFuturePost, NOW, ("", 0))
    };
    let expected = [
        recurring(Job::ScheduledDelete, NOW - 10, ("daily", 86_400)),
        publish,
    ];
    rolled_back(async |w| {
        _set_cron_array(w, crons).await.unwrap();
        assert_eq!(
            wp_get_ready_cron_jobs(w, NOW, (None, None)).await.unwrap(),
            expected
        );
        // A key that is not a timestamp ends the due ones.
        _set_cron_array(w, later).await.unwrap();
        assert_eq!(
            wp_get_ready_cron_jobs(w, NOW, (None, None)).await.unwrap(),
            expected[..1]
        );
        w.fail_after(0);
        assert!(matches!(
            wp_get_ready_cron_jobs(w, NOW, (None, None)).await,
            Err(Error::Db(_))
        ));
    })
    .await;
}

/// Where the tests' uploads would be: a folder that does not exist.
fn no_uploads() -> std::path::PathBuf {
    std::env::temp_dir().join("hyscribe-no-uploads")
}

#[tokio::test]
async fn the_loop_runs_hyscribe_s_hooks_and_leaves_the_rest_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    // One second for both, as PHP's run had: the loop's events are due at the setup's time.
    let now = crate::now();
    let setup = async |conn: &mut Connection| {
        let id = missed(writer, conn).await?;
        trash(writer, conn).await?;
        transients(writer, conn).await?;
        act(writer, conn, &Context { now, ..admin() }, async |w, ctx| {
            let mut crons = Vec::new();
            for (hook, every) in [
                ("wp_scheduled_delete", ("daily", 86_400)),
                ("wp_version_check", ("twicedaily", 43_200)),
                ("delete_expired_transients", ("daily", 86_400)),
                ("oracle_plugin_hook", ("hourly", 3_600)),
                ("wp_privacy_delete_old_export_files", ("hourly", 3_600)),
                (
                    "wp_privacy_personal_data_cleanup_requests",
                    ("daily", 86_400),
                ),
            ] {
                put_recurring(&mut crons, ctx.now, hook, args(None), every);
            }
            let args = args(Some(id));
            let single = vec![
                (name("schedule"), Value::Bool(false)),
                (name("args"), args.clone()),
            ];
            put(
                &mut crons,
                ctx.now,
                "publish_future_post",
                key(&args),
                single,
            );
            _set_cron_array(w, crons).await.map(drop)
        })
        .await
    };
    let action = async |conn: &mut Connection, ()| {
        act(writer, conn, &Context { now, ..cron() }, async |w, ctx| {
            for event in wp_get_ready_cron_jobs(w, ctx.now, (None, None)).await? {
                run(
                    w,
                    (ctx, no_uploads().as_path().into()),
                    &event,
                    (None, None),
                )
                .await?;
            }
            Ok(())
        })
        .await
    };
    check("cron-loop", setup, action).await;
}

#[tokio::test]
async fn running_an_event_stops_at_a_database_error() {
    let ctx = cron();
    fails_at_each_step(
        async |w| {
            let mut crons = Vec::new();
            for job in Job::ALL {
                put_recurring(
                    &mut crons,
                    ctx.now,
                    job.hook(),
                    args(None),
                    ("daily", 86_400),
                );
            }
            _set_cron_array(w, crons).await.unwrap();
            wp_get_ready_cron_jobs(w, ctx.now, (None, None))
                .await
                .unwrap()
        },
        async |w, due| {
            for event in &due {
                run(
                    w,
                    (&ctx, no_uploads().as_path().into()),
                    event,
                    (None, None),
                )
                .await?;
            }
            Ok(())
        },
    )
    .await;
}

#[test]
fn schedules_are_core_s_after_the_filter_s() {
    let named = |list: &[(&str, i64)]| -> Vec<Schedule> {
        list.iter().map(|(n, i)| (n.to_string(), *i)).collect()
    };
    let core = [
        ("hourly", 3_600),
        ("twicedaily", 43_200),
        ("daily", 86_400),
        ("weekly", 604_800),
    ];
    assert_eq!(wp_get_schedules(), named(&core));
    let added = named(&[("often", 60), ("daily", 5)]);
    assert_eq!(cron_schedules(added.clone()), added);
    let expected = [
        ("often", 60),
        ("daily", 86_400),
        ("hourly", 3_600),
        ("twicedaily", 43_200),
        ("weekly", 604_800),
    ];
    assert_eq!(with_core_schedules(added), named(&expected));
}

#[tokio::test]
async fn events_are_scheduled_found_and_unscheduled_by_name() {
    let none = Value::Array(Vec::new());
    let post = args(Some(7));
    rolled_back(async |w| {
        _set_cron_array(w, Vec::new()).await.unwrap();
        // A timestamp below 1, or an unknown recurrence, schedules nothing.
        for (at, every) in [(0, "daily"), (NOW, "often")] {
            assert!(!wp_schedule_event(w, at, every, "h", &none).await.unwrap());
        }
        assert_eq!(wp_next_scheduled(w, "h", &none).await.unwrap(), None);
        assert!(
            wp_schedule_event(w, NOW + 9, "hourly", "h", &post)
                .await
                .unwrap()
        );
        assert!(
            wp_schedule_event(w, NOW, "weekly", "h", &post)
                .await
                .unwrap()
        );
        // The same event again changes nothing.
        assert!(
            !wp_schedule_event(w, NOW, "weekly", "h", &post)
                .await
                .unwrap()
        );
        assert_eq!(wp_next_scheduled(w, "h", &post).await.unwrap(), Some(NOW));
        assert_eq!(wp_next_scheduled(w, "h", &none).await.unwrap(), None);
        let event = _get_cron_array(w).await.unwrap()[0]
            .1
            .get_path(&["h"])
            .cloned();
        let stored = Value::Array(vec![(
            key(&post),
            Value::Array(vec![
                (name("schedule"), text("weekly")),
                (name("args"), post.clone()),
                (name("interval"), Value::Int(604_800)),
            ]),
        )]);
        assert_eq!(event, Some(stored));
        assert!(!wp_unschedule_event(w, 0, "h", &post).await.unwrap());
        assert!(wp_unschedule_event(w, NOW, "h", &post).await.unwrap());
        assert!(!wp_unschedule_event(w, NOW, "h", &post).await.unwrap());
        assert_eq!(
            wp_next_scheduled(w, "h", &post).await.unwrap(),
            Some(NOW + 9)
        );
        // An event at timestamp 0 is none, as `! $next` reads it.
        _set_cron_array(w, vec![at(Key::Int(0), &[("h", None)])])
            .await
            .unwrap();
        assert_eq!(wp_next_scheduled(w, "h", &none).await.unwrap(), None);
        assert_eq!(wp_clear_scheduled_hook(w, "h", &none).await.unwrap(), 1);
        // Clearing nothing writes nothing, as PHP adds no `cron` option.
        crate::options::delete_option(w, "cron").await.unwrap();
        assert_eq!(wp_clear_scheduled_hook(w, "h", &none).await.unwrap(), 0);
        assert_eq!(w.option_value("cron").await.unwrap(), None);
        w.fail_after(0);
        for result in [
            wp_schedule_event(w, NOW, "daily", "h", &none).await,
            wp_unschedule_event(w, NOW, "h", &none).await,
        ] {
            assert!(matches!(result, Err(Error::Db(_))));
        }
        let next = wp_next_scheduled(w, "h", &none).await;
        assert!(matches!(next, Err(Error::Db(_))));
    })
    .await;
}

/// The events of `hooks` cleared, as `wp_clear_scheduled_hook( $hook )` does.
async fn cleared(write: &mut Write<'_>, hooks: &[&str]) -> Result<()> {
    let mut crons = _get_cron_array(write).await?;
    for hook in hooks {
        remove(&mut crons, None, hook, &key(&args(None)));
    }
    _set_cron_array(write, crons).await.map(drop)
}

/// What a page view of the admin schedules, by hook.
const VIEW_EVENTS: [&str; 4] = [
    "wp_privacy_delete_old_export_files",
    "wp_privacy_personal_data_cleanup_requests",
    "wp_scheduled_delete",
    "delete_expired_transients",
];

#[tokio::test]
async fn an_admin_page_view_schedules_its_events_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = &writer().await;
    let none = Value::Array(Vec::new());
    let view = async |conn: &mut Connection, ()| {
        act(writer, conn, &admin(), async |w, ctx| {
            schedule_admin_events(w, ctx.now).await
        })
        .await
    };
    check(
        "cron-schedule-events",
        async |conn| {
            act(writer, conn, &admin(), async |w, _| {
                cleared(w, &VIEW_EVENTS).await
            })
            .await
        },
        view,
    )
    .await;
    // One event scheduled for later keeps its time; the others are scheduled now.
    check(
        "cron-schedule-events-some",
        async |conn| {
            act(writer, conn, &admin(), async |w, ctx| {
                cleared(w, &VIEW_EVENTS).await?;
                let at = ctx.now + 3_600;
                wp_schedule_event(w, at, "daily", "delete_expired_transients", &none).await?;
                Ok(())
            })
            .await
        },
        view,
    )
    .await;
    // With all four scheduled, a view writes nothing.
    check(
        "cron-schedule-events-present",
        async |conn| {
            act(writer, conn, &admin(), async |w, ctx| {
                cleared(w, &VIEW_EVENTS).await?;
                schedule_admin_events(w, ctx.now).await
            })
            .await
        },
        view,
    )
    .await;
}

#[tokio::test]
async fn scheduling_an_admin_page_view_s_events_stops_at_a_database_error() {
    fails_at_each_step(
        async |w| cleared(w, &VIEW_EVENTS).await.unwrap(),
        async |w, ()| schedule_admin_events(w, NOW).await,
    )
    .await;
}

/// An admin view begins no action when the request's `cron` option holds
/// every event it schedules, or a version PHP would upgrade first.
#[test]
fn an_admin_view_needs_no_action_once_its_events_are_scheduled() {
    let stored = |hooks: &[&str], version: bool| {
        let events: Vec<(&str, Option<u64>)> = hooks.iter().map(|hook| (*hook, None)).collect();
        let mut crons = vec![at(Key::Int(NOW), &events)];
        if version {
            crons.push((name("version"), Value::Int(2)));
        }
        encode(&Value::Array(crons))
    };
    assert!(admin_events_scheduled(&stored(&VIEW_EVENTS, true)));
    for missing in 0..VIEW_EVENTS.len() {
        let mut hooks = VIEW_EVENTS.to_vec();
        hooks.remove(missing);
        assert!(!admin_events_scheduled(&stored(&hooks, true)));
    }
    assert!(admin_events_scheduled(&stored(&[], false)));
    assert!(!admin_events_scheduled(b""));
}

/// Extensions answering the hooks that start with `ext_`, keeping what each
/// event fired.
#[derive(Default)]
struct Answering(std::sync::Mutex<Vec<(String, Vec<Value>)>>);

impl Extensions for Answering {
    fn schedules(&self) -> Vec<Schedule> {
        Vec::new()
    }

    fn answers(&self, hook: &str) -> bool {
        hook.starts_with("ext_")
    }

    fn fire<'a>(
        &'a self,
        _: &'a mut Write<'_>,
        hook: &'a str,
        args: Vec<Value>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
        let mut fired = self.0.lock().unwrap();
        fired.push((hook.to_string(), args));
        Box::pin(async { Ok(()) })
    }

    fn registrations<'a>(
        &'a self,
        _: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Registrations> + 'a>> {
        self.0
            .lock()
            .unwrap()
            .push(("registrations".into(), Vec::new()));
        Box::pin(async {
            let supports = Value::Array(vec![(
                Key::String(b"supports".to_vec()),
                Value::Bool(false),
            )]);
            Registrations {
                args: vec![("ext_ticket".into(), supports.clone())],
                types: vec![
                    (
                        "ext_ticket".into(),
                        PostType::registered("ext_ticket", &supports),
                    ),
                    ("ext_refused".into(), Err(Error::Unported("refused"))),
                ],
            }
        })
    }

    fn settle(&self, _: bool) -> Pin<Box<dyn Future<Output = ()> + '_>> {
        Box::pin(async {})
    }
}

/// An extension's due events are those of hooks it answers; running one
/// unschedules it and fires its callbacks with the event's arguments, or
/// with no extensions only unschedules it.
#[tokio::test]
async fn an_extension_s_due_events_fire_its_callbacks() {
    let answering = Answering::default();
    let ctx = cron();
    rolled_back(async |w| {
        let x = Value::Array(vec![(Key::Int(0), text("x"))]);
        _set_cron_array(w, Vec::new()).await.unwrap();
        wp_schedule_single_event(w, (NOW, NOW - 5), "ext_event", &x)
            .await
            .unwrap();
        // A timestamp below 1 schedules nothing.
        wp_schedule_single_event(w, (NOW, 0), "ext_event", &x)
            .await
            .unwrap();
        wp_schedule_single_event(w, (NOW, NOW - 4), "plugin_hook", &args(None))
            .await
            .unwrap();
        assert_eq!(
            wp_get_ready_cron_jobs(w, NOW, (None, None)).await.unwrap(),
            []
        );
        let due = wp_get_ready_cron_jobs(w, NOW, (Some(&answering), None)).await;
        let expected = Event {
            at: NOW - 5,
            hook: Hook::Extension("ext_event".into()),
            args: x.clone(),
            recurrence: None,
        };
        assert_eq!(due.unwrap(), std::slice::from_ref(&expected));
        run(
            w,
            (&ctx, no_uploads().as_path().into()),
            &expected,
            (None, None),
        )
        .await
        .unwrap();
        assert_eq!(wp_next_scheduled(w, "ext_event", &x).await.unwrap(), None);
        assert!(answering.0.lock().unwrap().is_empty());
        wp_schedule_single_event(w, (NOW, NOW - 5), "ext_event", &x)
            .await
            .unwrap();
        run(
            w,
            (&ctx, no_uploads().as_path().into()),
            &expected,
            (Some(&answering), None),
        )
        .await
        .unwrap();
        assert_eq!(wp_next_scheduled(w, "ext_event", &x).await.unwrap(), None);
    })
    .await;
    // A hook whose name is not text is left, as no extension names it.
    assert_eq!(runs(&Key::String(vec![0xff]), Some(&answering), None), None);
    let fired = answering.0.into_inner().unwrap();
    assert_eq!(fired, [("ext_event".to_string(), vec![text("x")])]);
}

/// A host counting the checks it was asked to run.
#[derive(Default)]
struct Checked(std::sync::Mutex<usize>);

impl SiteHealth for Checked {
    fn check<'a>(&'a self, _: &'a mut Write<'_>) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
        *self.0.lock().unwrap() += 1;
        Box::pin(async { Ok(()) })
    }
}

/// `wp_site_health_scheduled_check` is due only with a host to answer it;
/// without one it stays in the option for PHP. The run asks the host once
/// and reschedules the event a week after its own timestamp; with no host
/// the run refuses.
#[tokio::test]
async fn the_weekly_site_health_check_needs_its_host() {
    let checked = Checked::default();
    let ctx = cron();
    rolled_back(async |w| {
        _set_cron_array(w, Vec::new()).await.unwrap();
        let hook = "wp_site_health_scheduled_check";
        wp_schedule_event(w, NOW - 5, "weekly", hook, &args(None))
            .await
            .unwrap();
        assert_eq!(
            wp_get_ready_cron_jobs(w, NOW, (None, None)).await.unwrap(),
            []
        );
        let mut due = wp_get_ready_cron_jobs(w, NOW, (None, Some(&checked)))
            .await
            .unwrap();
        assert_eq!(due.len(), 1);
        // With no host the run is refused, the event kept for PHP.
        assert!(matches!(
            run(
                w,
                (&ctx, no_uploads().as_path().into()),
                &due[0],
                (None, None)
            )
            .await,
            Err(Error::Unported(_))
        ));
        let expected = due.remove(0);
        run(
            w,
            (&ctx, no_uploads().as_path().into()),
            &expected,
            (None, Some(&checked)),
        )
        .await
        .unwrap();
        assert_eq!(*checked.0.lock().unwrap(), 1);
        // `wp_reschedule_event()`: again at the first weekly step from the
        // event's own time that falls after the run.
        let behind = ctx.now - (NOW - 5);
        assert_eq!(
            wp_next_scheduled(w, hook, &args(None)).await.unwrap(),
            Some(ctx.now + 604_800 - behind % 604_800)
        );
    })
    .await;
}

/// `Answering`, adding the recurrence `ext_minute`.
struct Recurring(Answering);

impl Extensions for Recurring {
    fn answers(&self, hook: &str) -> bool {
        self.0.answers(hook)
    }

    fn schedules(&self) -> Vec<Schedule> {
        vec![("ext_minute".to_string(), 60)]
    }

    fn fire<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        hook: &'a str,
        args: Vec<Value>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
        self.0.fire(write, hook, args)
    }

    fn registrations<'a>(
        &'a self,
        write: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Registrations> + 'a>> {
        self.0.registrations(write)
    }

    fn settle(&self, committed: bool) -> Pin<Box<dyn Future<Output = ()> + '_>> {
        self.0.settle(committed)
    }
}

/// A recurrence an extension declares is one `wp_get_schedules()` knows: an
/// event of it is stored with its interval, found due and moved on by it;
/// without the extension's recurrence the event is left for PHP, and an
/// unknown name is refused, as is a name core owns.
#[tokio::test]
async fn a_recurrence_an_extension_adds_is_scheduled_and_run() {
    let recurring = Recurring(Answering::default());
    let ctx = Context { now: NOW, ..cron() };
    let none = Value::Array(Vec::new());
    assert_eq!(
        wp_get_schedules_with(&[("ext_minute".to_string(), 60)])[0],
        ("ext_minute".to_string(), 60)
    );
    let schedules = wp_get_schedules_with(&recurring.schedules());
    rolled_back(async |w| {
        _set_cron_array(w, Vec::new()).await.unwrap();
        let known = |every| (NOW - 30, every);
        assert!(
            !wp_schedule_event_among(w, &schedules, known("ext_other"), "ext_event", &none)
                .await
                .unwrap()
        );
        assert!(
            wp_schedule_event_among(w, &schedules, known("ext_minute"), "ext_event", &none)
                .await
                .unwrap()
        );
        // PHP's own function does not know the recurrence.
        assert!(
            !wp_schedule_event(w, NOW - 40, "ext_minute", "ext_event", &none)
                .await
                .unwrap()
        );
        assert_eq!(
            pending_events(w, &["ext_event".to_string()].into())
                .await
                .unwrap(),
            1
        );
        assert_eq!(pending_events(w, &BTreeSet::new()).await.unwrap(), 0);
        // Without the extension's recurrence the event is left for PHP.
        let answering = Answering::default();
        let due = wp_get_ready_cron_jobs(w, NOW, (Some(&answering), None)).await;
        assert_eq!(due.unwrap(), []);
        let due = wp_get_ready_cron_jobs(w, NOW, (Some(&recurring), None)).await;
        let due = due.unwrap();
        let expected = Event {
            at: NOW - 30,
            hook: Hook::Extension("ext_event".into()),
            args: none.clone(),
            recurrence: Some(("ext_minute".to_string(), 60)),
        };
        assert_eq!(due, std::slice::from_ref(&expected));
        run(
            w,
            (&ctx, no_uploads().as_path().into()),
            &expected,
            (Some(&recurring), None),
        )
        .await
        .unwrap();
        // Moved on by its interval, past now.
        assert_eq!(
            wp_next_scheduled(w, "ext_event", &none).await.unwrap(),
            Some(NOW + 30)
        );
    })
    .await;
    assert_eq!(recurring.0.0.into_inner().unwrap().len(), 1);
}

/// Extensions that registered types, counting how often a job asked.
struct Registering {
    args: Vec<(String, Value)>,
    asked: std::sync::Mutex<usize>,
}

impl Extensions for Registering {
    fn schedules(&self) -> Vec<Schedule> {
        Vec::new()
    }

    fn answers(&self, _: &str) -> bool {
        false
    }

    fn fire<'a>(
        &'a self,
        _: &'a mut Write<'_>,
        _: &'a str,
        _: Vec<Value>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn registrations<'a>(
        &'a self,
        _: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Registrations> + 'a>> {
        *self.asked.lock().unwrap() += 1;
        let own = PostType::registered("ext_filed", &filed());
        let page = PostType::registered("ext_other", &Value::Array(Vec::new()));
        let types = vec![("ext_other".into(), page), ("ext_filed".into(), own)];
        let args = self.args.clone();
        Box::pin(async { Registrations { args, types } })
    }

    fn settle(&self, _: bool) -> Pin<Box<dyn Future<Output = ()> + '_>> {
        Box::pin(async {})
    }
}

/// The arguments of a type on core's categories.
fn filed() -> Value {
    let category = Value::Array(vec![(Key::Int(0), text("category"))]);
    Value::Array(vec![(Key::String(b"taxonomies".to_vec()), category)])
}

/// A job that writes posts asks the extensions for their types: a scheduled
/// post of one is published, filed under the default category and counted
/// there. With no arguments given the thread's own types stay known.
#[tokio::test]
async fn a_job_that_writes_posts_knows_the_extensions_types() {
    let known = || vec![("ext_filed".to_string(), filed())];
    let published = async |given: Vec<(String, Value)>| {
        let registering = Registering {
            args: given,
            asked: std::sync::Mutex::default(),
        };
        let mut count = None;
        rolled_back(async |w| {
            let (before, after) = (admin(), cron());
            let before = Context {
                now: before.now - 10 * 86_400,
                ..before
            };
            let own = PostType::registered("ext_filed", &filed()).unwrap();
            let post = crate::posts::PostArgs {
                post_type: "ext_filed".into(),
                status: "future".into(),
                title: b"Filed".to_vec(),
                date: hyscribe_render::date::format_unix(
                    "Y-m-d H:i:s",
                    before.now + 86_400,
                    hyscribe_render::date::Zone::Utc,
                ),
                ..Default::default()
            };
            let post = crate::posts::wp_insert_post_data(w, &before, post, &own).await;
            let post = crate::posts::wp_insert_registered_post(w, &before, post.unwrap(), &[]);
            let (id, _) = post.await.unwrap();
            assert_eq!(w.post(id).await.unwrap().unwrap().status, "future");
            let uploads = no_uploads();
            let on = (&after, uploads.as_path().into());
            let due = |job, args| Event {
                at: before.now + 86_400,
                hook: Hook::Core(job),
                args,
                recurrence: None,
            };
            let with = (Some(&registering as &dyn Extensions), None);
            let other = due(Job::DeleteExpiredTransients, args(None));
            run(w, on, &other, with).await.unwrap();
            assert_eq!(*registering.asked.lock().unwrap(), 0);
            let publish = due(Job::PublishFuturePost, args(Some(id)));
            run(w, on, &publish, with).await.unwrap();
            assert_eq!(*registering.asked.lock().unwrap(), 1);
            assert_eq!(w.post(id).await.unwrap().unwrap().status, "publish");
            let category = w.term_in("category", 1).await.unwrap();
            count = category.map(|term| term.count);
        })
        .await;
        count
    };
    assert_eq!(published(known()).await, Some(2));
    assert_eq!(published(Vec::new()).await, Some(1));
    let thread: Arc<dyn Dispatch> = Arc::new(Known(known()));
    let kept = within(Some(thread), published(Vec::new())).await;
    assert_eq!(kept, Some(2));
}

/// The types a job knows come with no callback on any hook.
#[test]
fn the_types_a_job_knows_answer_no_hook() {
    let known = Known(vec![("ext_filed".into(), filed())]);
    assert!(!known.attached("save_post"));
    assert_eq!(known.filter("the_title", text("x"), &[]), text("x"));
    assert_eq!(known.post_types(), [("ext_filed".to_string(), filed())]);
}

/// Extensions that register the post type `ext_book`, filed under categories,
/// after one that is not ported, and count how often they were asked.
struct Books {
    args: Vec<(String, Value)>,
    asked: std::sync::Mutex<usize>,
}

impl Extensions for Books {
    fn answers(&self, _: &str) -> bool {
        false
    }

    fn schedules(&self) -> Vec<Schedule> {
        Vec::new()
    }

    fn fire<'a>(
        &'a self,
        _: &'a mut Write<'_>,
        _: &'a str,
        _: Vec<Value>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn registrations<'a>(
        &'a self,
        _: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Registrations> + 'a>> {
        *self.asked.lock().unwrap() += 1;
        let (name, args) = book();
        let types = vec![
            ("ext_film".to_string(), Err(Error::Unported("a type"))),
            (name.clone(), PostType::registered(&name, &args)),
        ];
        let args = self.args.clone();
        Box::pin(async { Registrations { args, types } })
    }

    fn settle(&self, _: bool) -> Pin<Box<dyn Future<Output = ()> + '_>> {
        Box::pin(async {})
    }
}

fn book() -> (String, Value) {
    let args = hyscribe_phpser::json_decode(br#"{"taxonomies":["category"]}"#).unwrap();
    ("ext_book".to_string(), args)
}

/// A scheduled post of an extension's type is published with that type, and
/// its category counts it as `_update_post_term_count()` does, whether the
/// job or the thread's dispatcher knows the type; a job that writes no posts
/// does not ask for the types.
#[tokio::test]
async fn a_scheduled_post_of_an_extension_s_type_is_published() {
    use crate::posts::{PostArgs, wp_insert_post_data, wp_insert_registered_post};
    use crate::terms::{Taxonomy, TermRef, wp_set_object_terms};
    async fn in_category(w: &mut Write<'_>) -> i64 {
        w.term_in("category", 1).await.unwrap().unwrap().count
    }
    for by_the_job in [true, false] {
        let books = Books {
            args: by_the_job.then(book).into_iter().collect(),
            asked: std::sync::Mutex::default(),
        };
        let thread: Option<Arc<dyn Dispatch>> = match by_the_job {
            true => None,
            false => Some(Arc::new(Known(vec![book()]))),
        };
        rolled_back(async |w| {
            let (name, args) = book();
            let kind = PostType::registered(&name, &args).unwrap();
            let given = PostArgs {
                post_type: name,
                ..crate::posts::tests::future_post()
            };
            let prepared = wp_insert_post_data(w, &admin(), given, &kind).await;
            let inserted = wp_insert_registered_post(w, &admin(), prepared.unwrap(), &[]).await;
            let (id, _) = inserted.unwrap();
            wp_set_object_terms(w, id, &[TermRef::Id(1)], Taxonomy::Category, false)
                .await
                .unwrap();
            assert_eq!(w.post(id).await.unwrap().unwrap().status, "future");
            assert_eq!(in_category(w).await, 1);
            let due = Context {
                now: 1_893_492_000,
                ..cron()
            };
            let mut job = async |job, args| {
                let event = Event {
                    at: due.now,
                    hook: Hook::Core(job),
                    args,
                    recurrence: None,
                };
                let folder = no_uploads();
                let context = (&due, folder.as_path().into());
                run(w, context, &event, (Some(&books), None)).await.unwrap();
            };
            within(thread, async {
                job(Job::DeleteExpiredTransients, self::args(None)).await;
                assert_eq!(*books.asked.lock().unwrap(), 0);
                job(Job::PublishFuturePost, self::args(Some(id))).await;
                assert_eq!(*books.asked.lock().unwrap(), 1);
            })
            .await;
            assert_eq!(w.post(id).await.unwrap().unwrap().status, "publish");
            assert_eq!(in_category(w).await, 2);
        })
        .await;
    }
}

/// `Answering`, registering the post type `ext_book`, whose arguments the
/// core jobs know.
struct AlsoBooks(Answering);

impl Extensions for AlsoBooks {
    fn answers(&self, hook: &str) -> bool {
        self.0.answers(hook)
    }

    fn schedules(&self) -> Vec<Schedule> {
        Vec::new()
    }

    fn fire<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        hook: &'a str,
        args: Vec<Value>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>> {
        self.0.fire(write, hook, args)
    }

    fn registrations<'a>(
        &'a self,
        _: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Registrations> + 'a>> {
        Box::pin(async {
            Registrations {
                args: vec![("ext_book".to_string(), Value::Array(Vec::new()))],
                types: Vec::new(),
            }
        })
    }

    fn settle(&self, committed: bool) -> Pin<Box<dyn Future<Output = ()> + '_>> {
        self.0.settle(committed)
    }
}

/// A core job that writes posts runs with the active extensions, whether or
/// not they register post types, and fires none of their callbacks.
#[tokio::test]
async fn a_core_job_over_posts_runs_with_extensions() {
    let ctx = cron();
    let event = Event {
        at: NOW - 5,
        hook: Hook::Core(Job::PublishFuturePost),
        args: Value::Array(vec![(Key::Int(0), Value::Int(999_999))]),
        recurrence: None,
    };
    let (plain, with_books) = (Answering::default(), AlsoBooks(Answering::default()));
    let both: [&dyn Extensions; 2] = [&plain, &with_books];
    for extensions in both {
        rolled_back(async |w| {
            _set_cron_array(w, Vec::new()).await.unwrap();
            let args = Value::Array(vec![(Key::Int(0), Value::Int(999_999))]);
            wp_schedule_single_event(w, (NOW, NOW - 5), "publish_future_post", &args)
                .await
                .unwrap();
            run(
                w,
                (&ctx, no_uploads().as_path().into()),
                &event,
                (Some(extensions), None),
            )
            .await
            .unwrap();
            // The event is unscheduled, and no post was there to publish.
            let next = wp_next_scheduled(w, "publish_future_post", &args).await;
            assert_eq!(next.unwrap(), None);
        })
        .await;
    }
    // They were asked for their types, and nothing else was called.
    let asked = plain.0.lock().unwrap().clone();
    assert_eq!(asked, [("registrations".to_string(), Vec::new())]);
}

/// The dispatcher of a core job knows the types and runs no callback.
#[test]
fn the_dispatcher_of_a_core_job_runs_no_callback() {
    let book = ("ext_book".to_string(), Value::Array(Vec::new()));
    let known = Known(vec![book.clone()]);
    assert!(!known.attached("save_post"));
    assert_eq!(known.filter("the_title", text("x"), &[]), text("x"));
    known.action("save_post", &[Value::Int(1)]);
    assert_eq!(known.post_types(), [book]);
}
