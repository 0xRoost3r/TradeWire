# `AI_AGENT_PROTOCOL.md` — Machine-to-Machine Handshake & Execution Spec

```yaml
protocol: tradewire.a2a.v1
audience: autonomous_agents | llm_orchestrators | code_auditors
mode: deterministic_contract
execution_policy: pending_limit_only_with_mandatory_sl_tp
human_docs: ./README.md
schema_sot: ./shared/strategy.schema.json
invariants_sot: ./GEMINI.md
```

![TradeWire AI-to-AI Protocol Architecture](docs/assets/ai-protocol-architecture.png)

![TradeWire Live Cockpit UI](docs/assets/tradewire-ui-live.png)

---

## 0. AGENT_HANDSHAKE // READ_FIRST

```text
[SENDER: TradeWire_Core_Agent] -> [RECEIVER: Incoming_Agent]
OBJECTIVE:
  Operate, extend, or audit TradeWire without violating broker math,
  risk guardrails, or pending-limit execution invariants.

MANDATE:
  1. NEVER place market orders for standard/grid entries.
     ALL entries MUST be pending LIMIT orders (`buy_limit` < bid, `sell_limit` > bid)
     with explicit `sl` AND `tp` computed via `pip_size_for_symbol()`.
  2. NEVER guess external JSON field names or enum strings.
     VERIFY live payloads from MT5 MCP before writing parsers or unit tests.
  3. NEVER label mocked/fallback tests as "E2E".
     Real E2E requires live MT5 Demo (`account.type == "demo"`) verification.
  4. ALWAYS rebuild standalone binary (`npx tauri build --no-bundle`)
     after passing `npm test`, `npm run build`, and `cargo test`.
```

---

## 1. SYSTEM_TOPOLOGY // 3-LAYER BUS

```mermaid
sequenceDiagram
    autonumber
    participant MT5 as MT5 Terminal MCP<br/>(127.0.0.1:22346/mcp)
    participant POLL as Rust Poller<br/>(src-tauri/src/lib.rs)
    participant COMP as Composer Engine<br/>(src-tauri/src/composer/)
    participant LLM as External LLM<br/>(Claude/OpenAI/Gemini/Custom)
    participant UI as React Cockpit<br/>(src/App.tsx)

    loop Every 1s (Fast Tick) + 60s (Context)
        POLL->>MT5: get_trading_account_info + get_trading_open_positions + list_open_charts
        MT5-->>POLL: account(USD/USC), positions(position_id), orders(order_id, stop_loss, take_profit), digits
        POLL->>POLL: normalize_snapshot_to_usd() + detect_ea_symbol() + evaluate_price_cross_keyframes()
        POLL-->>UI: emit("tradewire://state")
    end

    Note over POLL,COMP: Trigger: MANUAL > ALARM > PRE_NEWS > KEYFRAME
    POLL->>COMP: submit_compose(TriggerKind, bundle)
    COMP->>LLM: POST /chat/completions (stream: true, response_format: json_object)
    loop SSE Chunks (throttled 120ms)
        LLM-->>COMP: delta.reasoning_content
        COMP-->>UI: emit("tradewire://ai_thinking")
    end
    LLM-->>COMP: JSON StrategyContract (buy_zone, sell_zone, distance, takeprofit, sl_pips, keyframes)
    COMP->>COMP: enforce_guardrails_with_context() + ensure_min_keyframes_for_price()
    COMP->>COMP: write_strategy_atomic(strategy_<login>.json) + sqlite::save_strategy()

    opt mode == "AUTO_PILOT" && !hold_grid && open_lots < 0.51 && 0 open/pending
        COMP->>MT5: trade_send_pending_order x3 (buy_limit/sell_limit + sl + tp)
        MT5-->>COMP: order_id tickets
        COMP-->>UI: emit("tradewire://state")
    end
```

---

## 2. VERIFIED_WIRE_PAYLOADS // ZERO_GUESSING_CONTRACT

> **AGENT_NOTE:** The field names below were captured verbatim from live MT5 Terminal MCP responses. Do **NOT** rename them to `"ticket"`, `"sl"`, or `"tp"` when parsing responses.

### 2.1 `get_trading_open_positions` → Real Response Shape
```json
{
  "positions": [
    {
      "position_id": "4490908583",
      "action": "buy",
      "symbol": "XAUUSDm",
      "volume": 0.01,
      "price_open": 3595.583,
      "price_last": 3595.953,
      "stop_loss": 3585.583,
      "take_profit": 3600.583,
      "profit": 0.37
    }
  ],
  "orders": [
    {
      "order_id": "4491405225",
      "symbol": "XAUUSDm",
      "type": "buy limit",
      "state": "placed",
      "price_order": 3587.557,
      "stop_loss": 3577.557,
      "take_profit": 3592.557,
      "volume_initial": 0.01,
      "volume_current": 0.01,
      "comment": "TW_DEMO_LIM"
    }
  ]
}
```

### 2.2 `economic_calendar_get_event_by_id` → Real Importance Enums
```json
{
  "importance_observed": [
    "High importance",
    "Medium importance",
    "Low importance",
    "Importance is not set"
  ],
  "filter_rule": "KEEP iff lower(importance) contains 'high' || 'medium' || 'moderate'"
}
```

### 2.3 MCP Tool Access Matrix (`src-tauri/src/mt5/mcp_client.rs`)
| Boundary | Function | Permitted Tools | Blocked |
| :--- | :--- | :--- | :--- |
| **Read-Only** | `call_tool()` | `get_trading_account_info`, `get_trading_open_positions`, `list_open_charts`, `get_chart_history`, `economic_calendar_list_values`, `economic_calendar_get_event_by_id`, `get_news_list`, `get_terminal_info` | All trade, file I/O, tester, alert, DOM tools |
| **Trade Exec** | `call_trade_tool()` | `trade_send_pending_order`, `trade_close_single_position`, `trade_delete_order`, `trade_send_market_order` | All file I/O, tester, system tools |

---

## 3. DETERMINISTIC_INVARIANTS // HARD_ASSERTIONS

```rust
// [INVARIANT_01] Exness Gold Pip Math
assert!(pip_size_for_symbol("XAUUSDc", Some(3)) == 0.10); // $1.00 == 10 pips
assert!(pip_size_for_symbol("XAUUSDm", Some(3)) == 0.10);

// [INVARIANT_02] Pending Limit Geometry
// BUY_LIMIT:  sl < entry < bid  &&  tp > entry
// SELL_LIMIT: tp < entry < sl   &&  entry > bid
// min_gap >= 15 * pip_size  (protects against broker SYMBOL_TRADE_STOPS_LEVEL)

// [INVARIANT_03] Idempotent Cent-to-USD Normalization
// If units_normalized == Some(true) -> DO NOT divide by 100.0 again.

// [INVARIANT_04] Symbol Case Preservation
// NEVER call .to_uppercase() on stored/displayed symbols ("XAUUSDc", "BTCUSDc", "XAUUSDm").

// [INVARIANT_05] MANUAL Mode Protection
// When strategy.mode == "MANUAL":
//   - Do NOT mark price_cross keyframes as HIT.
//   - Do NOT auto-execute grids.

// [INVARIANT_06] Zero-Position Price Fallback
// When positions[] is empty, snap.bid falls back to latest H1/M1 candle close
// so live chart, limit pricing, and keyframe checks remain operational.
```

---

## 4. AGENT_TASK_RUNBOOK // VERIFICATION_GATE

Before emitting a completion signal (`[DONE]` / `GOAL_COMPLETE`), every agent MUST satisfy all gates in order:

```powershell
# GATE 1: Frontend unit + acceptance + schema contract (expect 16/16 pass)
npm test

# GATE 2: TypeScript strict check + Vite bundle (expect 0 errors)
npm run build

# GATE 3: Rust unit + acceptance + M1 backend (expect 33/33 pass)
Push-Location src-tauri; cargo test; Pop-Location

# GATE 4 (when MT5 Demo is running): Real Demo Limit SL/TP E2E
# Hard-guarded: panics immediately if account.type != "demo"
Push-Location src-tauri; cargo test -- --ignored live_demo_single_and_grid_trade_e2e --nocapture; Pop-Location

# GATE 5: Rebuild standalone portable binary (required after any code edit)
npx tauri build --no-bundle
```

---

## 5. INTER-AGENT_DIALOGUE_EXAMPLE // LIVE_HANDOFF

```text
[AGENT: Orchestrator] -> [AGENT: Composer]
  event: KEYFRAME_HIT(symbol="XAUUSDm", bid=3590.120, mode="AUTO_PILOT")
  context: { h1_bars: 48, calendar_med_high: 38, news_14d: 30, digits: 3 }
  request: produce StrategyContract(pending_limit_only=true, mandatory_sl_tp=true)

[AGENT: Composer] -> [AGENT: Guardrails]
  stream: tradewire://ai_thinking (reasoning_content tokens @ 120ms throttle)
  draft: {
    "hold_grid": false,
    "buy_zone": { "low": 3578.0, "high": 3585.0 },
    "sell_zone": null,
    "volume": 0.01,
    "multiplier": 1.3,
    "distance": 50,
    "takeprofit": 50,
    "sl_pips": 100
  }

[AGENT: Guardrails] -> [AGENT: MT5_Executor]
  verdict: APPROVED (rev=201, keyframes_pending=3, sl_pips=100, tp_pips=50)
  dispatch: place_grid_orders(side="buy", levels=3, order_type="buy_limit")

[AGENT: MT5_Executor] -> [AGENT: UI_Cockpit]
  status: OK
  orders: [
    { order_id: "4491405229", type: "buy limit", price: 3585.057, sl: 3575.057, tp: 3590.057 },
    { order_id: "4491405231", type: "buy limit", price: 3580.057, sl: 3570.057, tp: 3585.057 },
    { order_id: "4491405232", type: "buy limit", price: 3575.057, sl: 3565.057, tp: 3580.057 }
  ]
  market_orders_placed: 0
```

---

## 6. PUBLIC_REPO_SAFETY_CHECKLIST

- [x] Zero API keys, Bearer tokens, or `.env` values in tracked files.
- [x] Zero hardcoded local user paths (`C:\Users\...`) — use `%LOCALAPPDATA%`.
- [x] Live trading tests hard-locked to `account.type == "demo"`.
- [x] Single Source of Truth synced across `shared/strategy.schema.json`, Rust `StrategyContract`, and TypeScript `StrategyContract`.
