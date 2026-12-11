//! When an open app renews the notebook login: a pure decision on the wall clock, so a computer
//! that slept through ticks renews within a poll of waking up.

use std::time::{Duration, SystemTime};

/// The interval `notebooklm auth refresh --help` recommends: 15-20 minutes.
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15 * 60);

/// The longest single wait: the wall clock is looked at again at least this often.
pub const KEEPALIVE_POLL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepAliveStep {
    Wait(Duration),
    Renew,
}

/// Renews when the interval has passed on the wall clock since the last tick, or there was none.
/// A clock set back counts as no time passed.
pub fn decide(last: Option<SystemTime>, now: SystemTime, active: bool) -> KeepAliveStep {
    if !active {
        return KeepAliveStep::Wait(KEEPALIVE_POLL);
    }
    let Some(last) = last else {
        return KeepAliveStep::Renew;
    };
    let passed = now.duration_since(last).unwrap_or(Duration::ZERO);
    match KEEPALIVE_INTERVAL.checked_sub(passed) {
        Some(left) if !left.is_zero() => KeepAliveStep::Wait(left.min(KEEPALIVE_POLL)),
        _ => KeepAliveStep::Renew,
    }
}
