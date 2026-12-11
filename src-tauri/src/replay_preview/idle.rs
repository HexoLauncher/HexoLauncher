use std::time::{Duration, Instant};

/// Clock abstraction so idle timeout logic can be unit-tested deterministically without sleeping.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Tracks whether the replay editor window is open and when an idle preview client should stop.
#[derive(Debug)]
pub struct IdleTimer<C: Clock = SystemClock> {
    clock: C,
    editor_open: bool,
    deadline: Option<Instant>,
    generation: u64,
}

impl<C: Clock> IdleTimer<C> {
    pub fn new(clock: C) -> Self {
        Self {
            clock,
            editor_open: false,
            deadline: None,
            generation: 0,
        }
    }

    /// Marks the editor window as open and cancels any pending idle shutdown deadline.
    pub fn on_editor_opened(&mut self) -> u64 {
        self.editor_open = true;
        self.deadline = None;
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }

    /// Marks the editor window as closed and arms a shutdown deadline `timeout` from now.
    /// Returns `(generation, deadline)`.
    pub fn on_editor_closed(&mut self, timeout: Duration) -> (u64, Instant) {
        self.editor_open = false;
        let deadline = self.clock.now() + timeout;
        self.deadline = Some(deadline);
        self.generation = self.generation.wrapping_add(1);
        (self.generation, deadline)
    }

    /// Updates the deadline when the user changes `idle_timeout_minutes` while the editor is closed.
    pub fn update_timeout(&mut self, timeout: Duration) -> Option<(u64, Instant)> {
        if self.editor_open || self.deadline.is_none() {
            return None;
        }
        Some(self.on_editor_closed(timeout))
    }

    /// Clears the pending deadline when the preview client has already stopped.
    pub fn clear_deadline(&mut self) {
        self.deadline = None;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_editor_open(&self) -> bool {
        self.editor_open
    }

    /// Returns true if the editor is closed and the idle deadline has elapsed.
    pub fn is_expired(&self) -> bool {
        !self.editor_open && self.deadline.is_some_and(|d| self.clock.now() >= d)
    }

    /// Returns the remaining time until idle shutdown, or `None` if no deadline is armed.
    #[cfg(test)]
    pub fn remaining(&self) -> Option<Duration> {
        let deadline = self.deadline?;
        Some(deadline.saturating_duration_since(self.clock.now()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone)]
    struct FakeClock {
        now: Arc<Mutex<Instant>>,
    }

    impl FakeClock {
        fn new() -> Self {
            Self {
                now: Arc::new(Mutex::new(Instant::now())),
            }
        }

        fn advance(&self, delta: Duration) {
            let mut guard = self.now.lock().unwrap();
            *guard += delta;
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            *self.now.lock().unwrap()
        }
    }

    #[test]
    fn expires_after_configured_idle_timeout_and_cancels_on_reopen() {
        let clock = FakeClock::new();
        let mut timer = IdleTimer::new(clock.clone());

        let g1 = timer.on_editor_opened();
        assert!(timer.is_editor_open());
        assert!(!timer.is_expired());
        assert_eq!(timer.remaining(), None);

        let (g2, _) = timer.on_editor_closed(Duration::from_secs(300));
        assert_ne!(g1, g2);
        assert!(!timer.is_editor_open());
        assert!(!timer.is_expired());
        assert_eq!(timer.remaining(), Some(Duration::from_secs(300)));

        clock.advance(Duration::from_secs(299));
        assert!(!timer.is_expired());
        assert_eq!(timer.remaining(), Some(Duration::from_secs(1)));

        // Reopening before expiry cancels shutdown
        let g3 = timer.on_editor_opened();
        assert_ne!(g2, g3);
        clock.advance(Duration::from_secs(600));
        assert!(!timer.is_expired());
        assert_eq!(timer.remaining(), None);

        // Closing again arms a fresh 5-minute window
        let (g4, _) = timer.on_editor_closed(Duration::from_secs(300));
        assert_ne!(g3, g4);
        clock.advance(Duration::from_secs(300));
        assert!(timer.is_expired());
        assert_eq!(timer.remaining(), Some(Duration::ZERO));
    }

    #[test]
    fn zero_timeout_expires_immediately_on_close() {
        let clock = FakeClock::new();
        let mut timer = IdleTimer::new(clock);
        timer.on_editor_opened();
        timer.on_editor_closed(Duration::ZERO);
        assert!(timer.is_expired());
    }

    #[test]
    fn updating_timeout_rearms_only_when_closed_with_pending_deadline() {
        let clock = FakeClock::new();
        let mut timer = IdleTimer::new(clock.clone());

        timer.on_editor_opened();
        assert!(timer.update_timeout(Duration::from_secs(60)).is_none());

        timer.on_editor_closed(Duration::from_secs(300));
        assert!(timer.update_timeout(Duration::from_secs(30)).is_some());
        clock.advance(Duration::from_secs(30));
        assert!(timer.is_expired());

        timer.clear_deadline();
        assert!(!timer.is_expired());
        assert!(timer.update_timeout(Duration::from_secs(10)).is_none());
    }
}
