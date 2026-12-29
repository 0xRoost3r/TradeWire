//! Layer 3 — OUTPUT: Atomic strategy sync to MT5 EA/Overlay,
//! MT5 resource injection, and SQLite audit/strategy persistence.

pub use crate::db::sqlite;
pub use crate::mt5::bridge::write_strategy_atomic;
pub use crate::mt5::injector;
