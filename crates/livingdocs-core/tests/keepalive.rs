use std::time::{Duration, SystemTime};

use livingdocs_core::keepalive::{KeepAliveStep, decide};

fn minutes(count: u64) -> Duration {
    Duration::from_secs(count * 60)
}

fn noon() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_454_400)
}

#[test]
fn the_first_tick_renews_at_once() {
    assert_eq!(decide(None, noon(), true), KeepAliveStep::Renew);
}

#[test]
fn between_ticks_it_waits_at_most_a_minute_at_a_time() {
    let last = noon();

    assert_eq!(
        decide(Some(last), last + minutes(5), true),
        KeepAliveStep::Wait(minutes(1))
    );
}

#[test]
fn close_to_the_tick_it_waits_only_what_is_left() {
    let last = noon();

    assert_eq!(
        decide(
            Some(last),
            last + minutes(14) + Duration::from_secs(30),
            true
        ),
        KeepAliveStep::Wait(Duration::from_secs(30))
    );
}

#[test]
fn fifteen_minutes_after_the_last_tick_it_renews() {
    let last = noon();

    assert_eq!(
        decide(Some(last), last + minutes(15), true),
        KeepAliveStep::Renew
    );
}

#[test]
fn a_clock_three_hours_ahead_after_sleep_renews_at_once() {
    let last = noon();

    assert_eq!(
        decide(Some(last), last + minutes(180), true),
        KeepAliveStep::Renew
    );
}

#[test]
fn a_clock_set_back_waits_as_if_no_time_passed() {
    let last = noon();

    assert_eq!(
        decide(Some(last), last - minutes(10), true),
        KeepAliveStep::Wait(minutes(1))
    );
}

#[test]
fn an_inactive_keepalive_only_waits() {
    assert_eq!(decide(None, noon(), false), KeepAliveStep::Wait(minutes(1)));
    assert_eq!(
        decide(Some(noon()), noon() + minutes(180), false),
        KeepAliveStep::Wait(minutes(1))
    );
}
