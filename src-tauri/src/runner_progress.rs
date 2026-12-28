//! Bounded, non-blocking progress observation for the shared Runner kernel.
//!
//! The kernel never calls consumer code. It appends already-sanitized events
//! to this ring buffer while holding a short mutex, so an absent or slow
//! consumer can only cause the oldest buffered events to be dropped. It can
//! never block execution or grow memory without bound.

use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;

use crate::runner::{CaseStatus, RunStatus, RunSummary};

/// Number of events retained by default.
pub const DEFAULT_PROGRESS_CAPACITY: usize = 256;

/// Hard upper bound for a progress buffer. Larger requested capacities are
/// clamped, so a caller cannot turn the observation channel into an unbounded
/// allocation.
pub const MAX_PROGRESS_CAPACITY: usize = 1_024;

/// Safe progress payload. It intentionally carries no request/response data,
/// previews, script output, warning messages or raw error text.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RunProgressEventKind {
    RunStarted {
        planned_cases: u32,
    },
    CaseStarted {
        case_id: String,
        request_id: String,
        iteration: u32,
        occurrence: u32,
    },
    RetryScheduled {
        case_id: String,
        request_id: String,
        iteration: u32,
        occurrence: u32,
        failed_attempt: u32,
        next_attempt: u32,
    },
    CaseFinished {
        case_id: String,
        request_id: String,
        iteration: u32,
        occurrence: u32,
        status: CaseStatus,
        /// Coarse, closed-vocabulary reason (for example `assertion_failed`
        /// or `run_time_limit`); raw error text is never copied here.
        reason: Option<String>,
        attempts: u32,
    },
    RunFinished {
        status: RunStatus,
        exit_code: u8,
        termination_reason: String,
        summary: RunSummary,
    },
}

/// A buffered event with a monotonically increasing sequence number. Gaps in
/// the retained sequence are explained by `RunProgressSnapshot::dropped`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RunProgressEvent {
    pub sequence: u64,
    #[serde(flatten)]
    pub event: RunProgressEventKind,
}

/// Point-in-time view returned by `RunProgress::snapshot` or `drain`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunProgressSnapshot {
    pub capacity: usize,
    /// Total oldest events discarded because the ring was full since the
    /// latest `runStarted` event. `drain` does not reset this counter.
    pub dropped: u64,
    /// Sequence number that the next event will receive (`0` before the first
    /// `runStarted` is emitted by the kernel).
    pub next_sequence: u64,
    pub events: Vec<RunProgressEvent>,
}

#[derive(Debug, Default)]
struct ProgressState {
    events: VecDeque<RunProgressEvent>,
    dropped: u64,
    next_sequence: u64,
}

/// Thread-safe bounded event buffer. Create one per run (or reuse it; a new
/// `runStarted` resets the retained events and counters). The kernel emits
/// through `execute_plan_with_progress`.
#[derive(Debug)]
pub struct RunProgress {
    capacity: usize,
    state: Mutex<ProgressState>,
}

impl Default for RunProgress {
    fn default() -> Self {
        Self::new(DEFAULT_PROGRESS_CAPACITY)
    }
}

impl RunProgress {
    /// Create a bounded buffer. Zero is clamped to one, values over
    /// `MAX_PROGRESS_CAPACITY` are clamped to that hard maximum.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.clamp(1, MAX_PROGRESS_CAPACITY),
            state: Mutex::new(ProgressState::default()),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ProgressState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn push_locked(state: &mut ProgressState, capacity: usize, event: RunProgressEventKind) {
        state.next_sequence = state.next_sequence.saturating_add(1);
        let sequence = state.next_sequence;
        if state.events.len() >= capacity {
            state.events.pop_front();
            state.dropped = state.dropped.saturating_add(1);
        }
        state.events.push_back(RunProgressEvent { sequence, event });
    }

    /// Reset the buffer and emit the first event for a newly started run.
    pub(crate) fn begin_run(&self, planned_cases: u32) {
        let mut state = self.lock();
        state.events.clear();
        state.dropped = 0;
        state.next_sequence = 0;
        Self::push_locked(
            &mut state,
            self.capacity,
            RunProgressEventKind::RunStarted { planned_cases },
        );
    }

    pub(crate) fn push(&self, event: RunProgressEventKind) {
        let mut state = self.lock();
        Self::push_locked(&mut state, self.capacity, event);
    }

    /// Clone the currently retained events without consuming them. This never
    /// waits for a consumer and takes only the time needed to clone the
    /// bounded ring (at most `MAX_PROGRESS_CAPACITY` small events).
    pub fn snapshot(&self) -> RunProgressSnapshot {
        let state = self.lock();
        RunProgressSnapshot {
            capacity: self.capacity,
            dropped: state.dropped,
            next_sequence: state.next_sequence,
            events: state.events.iter().cloned().collect(),
        }
    }

    /// Take and clear the retained events. `dropped` and `next_sequence` are
    /// cumulative for the current run, so a consumer still sees how many
    /// events it missed.
    pub fn drain(&self) -> RunProgressSnapshot {
        let mut state = self.lock();
        let events = state.events.drain(..).collect();
        RunProgressSnapshot {
            capacity: self.capacity,
            dropped: state.dropped,
            next_sequence: state.next_sequence,
            events,
        }
    }

    /// Latest retained event, if any.
    pub fn latest(&self) -> Option<RunProgressEvent> {
        self.lock().events.back().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started() -> RunProgressEventKind {
        RunProgressEventKind::RunStarted { planned_cases: 1 }
    }

    #[test]
    fn capacity_is_clamped_and_ring_drops_oldest_events() {
        assert_eq!(RunProgress::new(0).capacity(), 1);
        assert_eq!(
            RunProgress::new(usize::MAX).capacity(),
            MAX_PROGRESS_CAPACITY
        );
        let progress = RunProgress::new(2);
        progress.begin_run(1);
        progress.push(started());
        progress.push(started());
        let snapshot = progress.snapshot();
        assert_eq!(snapshot.capacity, 2);
        assert_eq!(snapshot.events.len(), 2);
        assert_eq!(snapshot.dropped, 1);
        assert_eq!(snapshot.next_sequence, 3);
        assert_eq!(snapshot.events[0].sequence, 2);
        assert_eq!(snapshot.events[1].sequence, 3);
        assert_eq!(progress.latest().expect("latest").sequence, 3);
    }

    #[test]
    fn drain_preserves_gap_counter_and_begin_resets_for_next_run() {
        let progress = RunProgress::new(1);
        progress.begin_run(1);
        progress.push(started());
        let drained = progress.drain();
        assert_eq!(drained.events.len(), 1);
        assert_eq!(drained.dropped, 1);
        assert!(progress.snapshot().events.is_empty());
        progress.push(started());
        let after = progress.snapshot();
        assert_eq!(after.dropped, 1);
        assert_eq!(after.next_sequence, 3);
        progress.begin_run(2);
        let reset = progress.snapshot();
        assert_eq!(reset.events.len(), 1);
        assert_eq!(reset.events[0].sequence, 1);
        assert_eq!(reset.dropped, 0);
    }

    #[test]
    fn serialized_events_use_a_tagged_camel_case_shape() {
        let progress = RunProgress::new(4);
        progress.begin_run(3);
        let value = serde_json::to_value(progress.snapshot()).expect("snapshot JSON");
        assert_eq!(value["capacity"], 4);
        assert_eq!(value["events"][0]["sequence"], 1);
        assert_eq!(value["events"][0]["type"], "runStarted");
        assert_eq!(value["events"][0]["plannedCases"], 3);
        assert_eq!(value["nextSequence"], 1);
    }
}
