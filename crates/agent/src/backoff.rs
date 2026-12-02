//! Restart backoff for a crashed renderer: 1s, 2s, 5s, 10s, 30s, then give up
//! for the rest of a 10-minute window (design §5.4).

use std::time::{Duration, Instant};

pub const MAX_ATTEMPTS: u32 = 5;
pub const WINDOW: Duration = Duration::from_secs(600);

const DELAYS: [Duration; MAX_ATTEMPTS as usize] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

/// Restart budget of one renderer. Kept in memory; a clean exit resets nothing
/// because the renderer is simply gone.
#[derive(Debug, Clone, Copy)]
pub struct RestartPolicy {
    pub attempts: u32,
    pub first_seen: Instant,
}

impl RestartPolicy {
    pub fn fresh(now: Instant) -> Self {
        Self {
            attempts: 0,
            first_seen: now,
        }
    }
}

/// Next restart delay, or `None` when this renderer has used its budget.
pub fn next_delay(policy: &mut RestartPolicy, now: Instant) -> Option<Duration> {
    if now.saturating_duration_since(policy.first_seen) > WINDOW {
        policy.attempts = 0;
        policy.first_seen = now;
    }
    if policy.attempts >= MAX_ATTEMPTS {
        return None;
    }
    let delay = DELAYS[policy.attempts as usize];
    policy.attempts += 1;
    Some(delay)
}

/// `true` when the exit code means "stopped on purpose" (0) or "we killed it".
pub fn classify(code: Option<i32>) -> bool {
    matches!(code, Some(0) | None)
}

#[cfg(test)]
mod tests {
    use super::{RestartPolicy, classify, next_delay};
    use std::time::{Duration, Instant};

    #[test]
    fn delays_follow_the_spec_then_give_up() {
        let t0 = Instant::now();
        let mut policy = RestartPolicy::fresh(t0);
        let mut delays = Vec::new();
        for i in 0..5 {
            let at = t0 + Duration::from_secs(i);
            delays.push(next_delay(&mut policy, at).expect("delay"));
        }
        assert_eq!(
            delays,
            vec![
                Duration::from_secs(1),
                Duration::from_secs(2),
                Duration::from_secs(5),
                Duration::from_secs(10),
                Duration::from_secs(30),
            ]
        );
        assert!(
            next_delay(&mut policy, t0 + Duration::from_secs(6)).is_none(),
            "sixth attempt must give up"
        );
    }

    #[test]
    fn window_expiry_resets_the_budget() {
        let t0 = Instant::now();
        let mut policy = RestartPolicy::fresh(t0);
        for i in 0..5 {
            assert!(next_delay(&mut policy, t0 + Duration::from_secs(i)).is_some());
        }
        assert!(next_delay(&mut policy, t0 + Duration::from_secs(601)).is_some());
        assert_eq!(policy.attempts, 1, "budget restarted from zero");
    }

    #[test]
    fn clean_exit_is_not_a_crash() {
        assert!(classify(Some(0)));
        assert!(classify(None), "killed by us or the shell is not a crash loop");
        assert!(!classify(Some(2)));
        assert!(!classify(Some(0xC000_0005u32 as i32)));
    }
}
