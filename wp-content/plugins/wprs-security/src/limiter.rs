//! Thread-safe brute-force rate limiter, IP lockout table, and recent security event log.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of recent security events retained in memory / `wp_options`.
const MAX_EVENTS: usize = 50;
/// Maximum number of tracked IP buckets in memory to bound RAM under distributed floods.
const MAX_TRACKED_IPS: usize = 4096;

/// Active lockout record for an IP address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockoutEntry {
    pub ip: String,
    pub username: String,
    pub source: String,
    pub failed_attempts: u32,
    pub locked_at: u64,
    pub expires_at: u64,
}

impl LockoutEntry {
    /// Whole minutes remaining (rounded up, minimum 1 while active).
    pub fn remaining_mins(&self, now: u64) -> u64 {
        if self.expires_at <= now {
            0
        } else {
            (self.expires_at - now).div_ceil(60)
        }
    }
}

/// Recent security event displayed in the Security admin dashboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityEvent {
    pub timestamp: u64,
    pub ip: String,
    pub username: String,
    pub source: String,
    pub action: String,
}

/// Outcome of recording a failed authentication attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FailureOutcome {
    /// Still under the lockout threshold (`attempts_used`, `max_attempts`).
    Recorded { attempts: u32, max_attempts: u32 },
    /// Threshold reached or exceeded; IP is now locked out.
    LockedOut { remaining_mins: u64 },
}

#[derive(Debug, Default)]
struct LimiterState {
    /// Per-IP timestamps (unix seconds) of recent failed attempts.
    attempts: HashMap<String, Vec<u64>>,
    /// Currently active IP lockouts keyed by IP string.
    lockouts: HashMap<String, LockoutEntry>,
    /// Bounded ring buffer of recent security events (newest first).
    events: VecDeque<SecurityEvent>,
}

/// Shared brute-force rate limiter held in server state.
#[derive(Debug, Default)]
pub struct SecurityLimiter {
    inner: Mutex<LimiterState>,
}

impl SecurityLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current Unix timestamp in seconds.
    pub fn now_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    /// Check whether `ip` is currently locked out at `now`.
    /// Returns remaining minutes if locked out, or `None` if allowed.
    pub fn check_lockout_at(&self, ip: &str, now: u64) -> Option<u64> {
        let ip = normalize_ip(ip)?;
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let expired = guard
            .lockouts
            .get(&ip)
            .is_some_and(|entry| entry.expires_at <= now);
        if expired {
            guard.lockouts.remove(&ip);
            return None;
        }
        guard
            .lockouts
            .get(&ip)
            .map(|entry| entry.remaining_mins(now))
    }

    /// Check whether `ip` is currently locked out right now.
    pub fn check_lockout(&self, ip: &str) -> Option<u64> {
        self.check_lockout_at(ip, Self::now_secs())
    }

    /// Record a failed authentication attempt for `ip` at `now`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_failure_at(
        &self,
        ip: &str,
        username: &str,
        source: &str,
        max_attempts: u32,
        window_mins: u32,
        lockout_mins: u32,
        now: u64,
    ) -> FailureOutcome {
        let max_attempts = max_attempts.clamp(1, 100);
        let window_secs = u64::from(window_mins.clamp(1, 1440)) * 60;
        let lockout_secs = u64::from(lockout_mins.clamp(1, 10080)) * 60;
        let ip = normalize_ip(ip).unwrap_or_else(|| "unknown".into());
        let clean_user = sanitize_short(username, 64);

        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune_expired(&mut guard, now, window_secs);

        if let Some(existing) = guard.lockouts.get(&ip) {
            let remaining = existing.remaining_mins(now);
            push_event(
                &mut guard.events,
                SecurityEvent {
                    timestamp: now,
                    ip: ip.clone(),
                    username: clean_user,
                    source: source.to_owned(),
                    action: format!("blocked (locked out, {remaining}m left)"),
                },
            );
            return FailureOutcome::LockedOut {
                remaining_mins: remaining,
            };
        }

        if guard.attempts.len() >= MAX_TRACKED_IPS && !guard.attempts.contains_key(&ip) {
            // Evict oldest empty/stale buckets if under a distributed flood.
            guard.attempts.retain(|_, ts| {
                ts.last()
                    .is_some_and(|&last| now.saturating_sub(last) <= window_secs)
            });
            if guard.attempts.len() >= MAX_TRACKED_IPS
                && let Some(first_key) = guard.attempts.keys().next().cloned()
            {
                guard.attempts.remove(&first_key);
            }
        }

        let bucket = guard.attempts.entry(ip.clone()).or_default();
        bucket.retain(|&ts| now.saturating_sub(ts) <= window_secs);
        bucket.push(now);
        let count = bucket.len() as u32;

        if count >= max_attempts {
            guard.attempts.remove(&ip);
            let entry = LockoutEntry {
                ip: ip.clone(),
                username: clean_user.clone(),
                source: source.to_owned(),
                failed_attempts: count,
                locked_at: now,
                expires_at: now.saturating_add(lockout_secs),
            };
            let remaining = entry.remaining_mins(now);
            guard.lockouts.insert(ip.clone(), entry);
            push_event(
                &mut guard.events,
                SecurityEvent {
                    timestamp: now,
                    ip,
                    username: clean_user,
                    source: source.to_owned(),
                    action: format!("locked out for {lockout_mins}m after {count} failed attempts"),
                },
            );
            FailureOutcome::LockedOut {
                remaining_mins: remaining,
            }
        } else {
            push_event(
                &mut guard.events,
                SecurityEvent {
                    timestamp: now,
                    ip,
                    username: clean_user,
                    source: source.to_owned(),
                    action: format!("failed attempt ({count}/{max_attempts})"),
                },
            );
            FailureOutcome::Recorded {
                attempts: count,
                max_attempts,
            }
        }
    }

    /// Record a failed attempt using the current wall clock.
    pub fn record_failure(
        &self,
        ip: &str,
        username: &str,
        source: &str,
        max_attempts: u32,
        window_mins: u32,
        lockout_mins: u32,
    ) -> FailureOutcome {
        self.record_failure_at(
            ip,
            username,
            source,
            max_attempts,
            window_mins,
            lockout_mins,
            Self::now_secs(),
        )
    }

    /// Record a non-login security block event (e.g. XML-RPC or login lockout reject).
    pub fn record_block(&self, ip: &str, username: &str, source: &str, action: &str) {
        let now = Self::now_secs();
        let ip = normalize_ip(ip).unwrap_or_else(|| "unknown".into());
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        push_event(
            &mut guard.events,
            SecurityEvent {
                timestamp: now,
                ip,
                username: sanitize_short(username, 64),
                source: source.to_owned(),
                action: action.to_owned(),
            },
        );
    }

    /// Clear accumulated failed attempts for `ip` after a successful login.
    pub fn clear_failures(&self, ip: &str) {
        let Some(ip) = normalize_ip(ip) else {
            return;
        };
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.attempts.remove(&ip);
    }

    /// Immediately unlock a single IP address. Returns `true` if a lockout was removed.
    pub fn unlock_ip(&self, ip: &str) -> bool {
        let Some(ip) = normalize_ip(ip) else {
            return false;
        };
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.attempts.remove(&ip);
        guard.lockouts.remove(&ip).is_some()
    }

    /// Clear all active lockouts and attempt counters.
    pub fn clear_all_lockouts(&self) -> usize {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let count = guard.lockouts.len();
        guard.lockouts.clear();
        guard.attempts.clear();
        count
    }

    /// Clear the recent event log.
    pub fn clear_events(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.events.clear();
    }

    /// Snapshot all currently active (unexpired) lockouts, newest first.
    pub fn active_lockouts(&self) -> Vec<LockoutEntry> {
        let now = Self::now_secs();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.lockouts.retain(|_, entry| entry.expires_at > now);
        let mut list: Vec<LockoutEntry> = guard.lockouts.values().cloned().collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.locked_at));
        list
    }

    /// Snapshot recent security events (newest first).
    pub fn recent_events(&self) -> Vec<SecurityEvent> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.events.iter().cloned().collect()
    }
}

fn prune_expired(state: &mut LimiterState, now: u64, window_secs: u64) {
    state.lockouts.retain(|_, entry| entry.expires_at > now);
    state.attempts.retain(|_, ts| {
        ts.retain(|&t| now.saturating_sub(t) <= window_secs);
        !ts.is_empty()
    });
}

fn push_event(events: &mut VecDeque<SecurityEvent>, event: SecurityEvent) {
    events.push_front(event);
    while events.len() > MAX_EVENTS {
        events.pop_back();
    }
}

fn normalize_ip(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(64).collect())
}

fn sanitize_short(raw: &str, max: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}
