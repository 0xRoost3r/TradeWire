//! Layer 1 — INPUT: MT5 instance detection, live MCP & bridge ingestion,
//! M5/H1 candle & economic calendar collection, and user configuration.

pub use crate::composer::inputs;
pub use crate::config;
pub use crate::mt5::bridge::{
    bridge_dir, is_cent_snapshot, normalize_snapshot_to_usd, read_ack_status,
    read_state_snapshot, read_strategy_file, watch_bridge_files, BridgeEvent,
    BridgeWatcherHandle, BRIDGE_DIR_NAME,
};
pub use crate::mt5::detector;
pub use crate::mt5::mcp_client;
