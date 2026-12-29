use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    Manual = 100,
    Alarm = 80,
    PreNews = 60,
    Keyframe = 40,
}

impl TriggerKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            TriggerKind::Manual => "MANUAL",
            TriggerKind::Alarm => "ALARM",
            TriggerKind::PreNews => "PRE_NEWS",
            TriggerKind::Keyframe => "KEYFRAME",
        }
    }

    pub fn priority(&self) -> i32 {
        *self as i32
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct TriggerItem {
    pub kind: TriggerKind,
    pub reason: String,
    pub seq: u64,
}

impl Ord for TriggerItem {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.kind as i32)
            .cmp(&(other.kind as i32))
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for TriggerItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Priority Queue implementing `MANUAL (100) > ALARM (80) > PRE_NEWS (60) > KEYFRAME (40)`.
#[derive(Debug)]
pub struct TriggerQueue {
    heap: BinaryHeap<TriggerItem>,
    next_seq: u64,
}

impl TriggerQueue {
    pub fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
            next_seq: 0,
        }
    }

    pub fn push(&mut self, kind: TriggerKind, reason: impl Into<String>) -> u64 {
        self.next_seq += 1;
        let seq = self.next_seq;
        self.heap.push(TriggerItem {
            kind,
            reason: reason.into(),
            seq,
        });
        seq
    }

    pub fn pop(&mut self) -> Option<TriggerItem> {
        self.heap.pop()
    }

    /// Removes and returns true if the item with `seq` is still present in the queue.
    /// Returns false if it was superseded/cleared before execution.
    pub fn take_seq(&mut self, seq: u64) -> bool {
        let mut found = false;
        let retained: Vec<TriggerItem> = self
            .heap
            .drain()
            .filter(|item| {
                if item.seq == seq {
                    found = true;
                    false
                } else {
                    true
                }
            })
            .collect();
        self.heap = BinaryHeap::from(retained);
        found
    }

    pub fn peek(&self) -> Option<&TriggerItem> {
        self.heap.peek()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    /// Returns true if any queued trigger has strictly higher priority than `kind`.
    pub fn has_higher_priority_than(&self, kind: TriggerKind) -> bool {
        self.heap
            .peek()
            .is_some_and(|top| top.kind.priority() > kind.priority())
    }

    /// Drops any queued triggers whose priority is strictly lower than `min_kind`.
    /// Used when a higher-priority trigger (e.g. ALARM or MANUAL) supersedes a burst.
    pub fn clear_lower_priority_than(&mut self, min_kind: TriggerKind) {
        let min_p = min_kind.priority();
        let retained: Vec<TriggerItem> = self
            .heap
            .drain()
            .filter(|item| item.kind.priority() >= min_p)
            .collect();
        self.heap = BinaryHeap::from(retained);
    }

    /// Clears all pending triggers (e.g. after executing an overriding burst).
    pub fn clear(&mut self) {
        self.heap.clear();
    }
}

impl Default for TriggerQueue {
    fn default() -> Self {
        Self::new()
    }
}
