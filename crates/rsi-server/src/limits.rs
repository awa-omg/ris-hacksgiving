use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endpoint {
    Runs,
    Chat,
    Undo,
    Intake,
}

impl Endpoint {
    pub const fn limit(self) -> usize {
        match self {
            Self::Runs => 6,
            Self::Chat => 120,
            Self::Undo => 10,
            Self::Intake => 3,
        }
    }
}

#[derive(Debug)]
pub struct RateLimiter {
    window: Duration,
    hits: Mutex<HashMap<(Endpoint, IpAddr), VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn hourly() -> Self {
        Self::new(Duration::from_secs(3_600))
    }

    pub fn new(window: Duration) -> Self {
        Self {
            window,
            hits: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, endpoint: Endpoint, ip: IpAddr, now: Instant) -> Result<(), Duration> {
        let mut hits = self.hits.lock().unwrap_or_else(PoisonError::into_inner);
        let window = self.window;
        let entries = hits.entry((endpoint, ip)).or_default();
        while let Some(first) = entries.front() {
            if now.saturating_duration_since(*first) >= window {
                entries.pop_front();
            } else {
                break;
            }
        }
        if entries.len() >= endpoint.limit() {
            let retry_after = entries.front().map_or(window, |first| {
                window.saturating_sub(now.saturating_duration_since(*first))
            });
            return Err(retry_after);
        }
        entries.push_back(now);
        hits.retain(|_, recent| !recent.is_empty());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn address(last: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, last))
    }

    #[test]
    fn run_requests_are_limited_to_six_per_hour() {
        let limiter = RateLimiter::hourly();
        let start = Instant::now();
        for _ in 0..6 {
            assert!(limiter.check(Endpoint::Runs, address(1), start).is_ok());
        }
        assert!(limiter.check(Endpoint::Runs, address(1), start).is_err());
        assert!(limiter.check(Endpoint::Runs, address(2), start).is_ok());
    }

    #[test]
    fn chat_and_undo_have_their_own_budgets() {
        let limiter = RateLimiter::hourly();
        let start = Instant::now();
        for _ in 0..Endpoint::Chat.limit() {
            assert!(limiter.check(Endpoint::Chat, address(1), start).is_ok());
        }
        assert!(limiter.check(Endpoint::Chat, address(1), start).is_err());
        for _ in 0..10 {
            assert!(limiter.check(Endpoint::Undo, address(1), start).is_ok());
        }
        assert!(limiter.check(Endpoint::Undo, address(1), start).is_err());
    }

    #[test]
    fn the_window_slides_forward() {
        let limiter = RateLimiter::new(Duration::from_secs(60));
        let start = Instant::now();
        for _ in 0..6 {
            assert!(limiter.check(Endpoint::Runs, address(3), start).is_ok());
        }
        let later = start + Duration::from_secs(61);
        assert!(limiter.check(Endpoint::Runs, address(3), later).is_ok());
    }
}
