<div align="center">

![TradeWire Hero Banner](docs/assets/tradewire-banner.png)

# TradeWire

**AI-Native Pending-Limit Grid Cockpit & Composer Engine for MetaTrader 5**

[![Tauri v2](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app/)
[![React 19](https://img.shields.io/badge/React-19-61DAFB?style=flat-square&logo=react&logoColor=black)](https://react.dev/)
[![Rust](https://img.shields.io/badge/Rust-2021-DEA584?style=flat-square&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![MQL5](https://img.shields.io/badge/MetaTrader_5-MQL5_v3-34D399?style=flat-square)](https://www.metatrader5.com/)
[![Tests](https://img.shields.io/badge/Tests-49_Passing-10B981?style=flat-square)](#verification--testing)
[![AI Protocol](https://img.shields.io/badge/AI--to--AI-Protocol_v1-F59E0B?style=flat-square)](AI_AGENT_PROTOCOL.md)

[Architecture](#architecture) · [Limit-Only Execution](#pending-limit-sltp-architecture) · [AI-to-AI Protocol](AI_AGENT_PROTOCOL.md) · [Quick Start](#development--build) · [Domain Invariants](#domain-invariants)

</div>

---

> **For Autonomous AI Agents:** Read **[`AI_AGENT_PROTOCOL.md`](AI_AGENT_PROTOCOL.md)** for the machine-native specification, deterministic state machine, JSON-RPC allowlists, and hard safety assertions.

---

## Architecture

TradeWire is structured across both **code and UI** into a resizable **`1280×800`** 3-layer horizontal cockpit (`01 · INPUT` → `02 · PROCESSING` → `03 · OUTPUT`) designed with a **90/8/2 Monochrome-First** institutional palette:

![TradeWire AI Pipeline Architecture](docs/assets/ai-protocol-architecture.png)

### Live Cockpit Interface (`1280×800` · 90/8/2 Monochrome-First)

![TradeWire Live Cockpit UI](docs/assets/tradewire-ui-live.png)

```mermaid
flowchart LR
    subgraph L1["01 · INPUT (MT5 MCP + Bridge)"]
        A1["Account & Positions\n(USD Normalized)"]
        A2["H1 Candles\n(24h Fast -> 240h Full)"]
        A3["Economy Calendar\n(Week · Med/High · UTC+7)"]
        A4["MT5 News\n(Last Week - Today · UTC+7)"]
    end

    subgraph L2["02 · PROCESSING (Composer + Guardrails)"]
        B1["Priority Queue\nMANUAL > ALARM > PRE_NEWS > KEYFRAME"]
        B2["4-Provider AI Router\nClaude · OpenAI · Gemini · AIProvider"]
        B3["Live SSE Reasoning Stream\n(AI Thinking + Timer)"]
        B4["Deterministic Guardrails\nSL/TP Clamps · Min 2 Keyframes"]
    end

    subgraph L3["03 · OUTPUT (Limit Grid + Overlay)"]
        C1["Limit Execution (SL/TP)\nSingle Limit · N-Level Limit Grid"]
        C2["H1 Keyframe Chart\n(Full-Width SVG + Live Bid Tick)"]
        C3["Atomic Strategy Wire\n(strategy_<login>.json -> MT5 EA)"]
    end

    L1 --> L2 --> L3
```

---

## Pending-Limit SL/TP Architecture

TradeWire operates strictly on a **Pending-Limit-Only Execution Model** — **zero market orders**:

- **`BUY LIMIT`** orders are placed strictly **below** live market price with mandatory `SL < entry < TP`.
- **`SELL LIMIT`** orders are placed strictly **above** live market price with mandatory `TP < entry < SL`.
- **AI Composer Prompt (`sl_pips` + `takeprofit`)**: Every AI strategy proposes `buy_zone` / `sell_zone`, `distance`, `takeprofit` (`20..200` pips), `sl_pips` (`30..500` pips), and ≥ 2 `price_cross` keyframes anchored to live `bid`.
- **`AUTO_PILOT` Auto-Execution**: After a successful `Compose` in `AUTO_PILOT` mode (when `hold_grid == false`, `open_lots < 0.51`, and the symbol has no open positions/orders), TradeWire automatically places a **3-level Pending Limit Grid with SL & TP** via MT5 MCP and updates the UI in real time.
- **Explicit MCP Tool Separation**:
  - **8 Read-Only Tools (`ALLOWED_TOOLS`)**: `get_trading_account_info`, `get_trading_open_positions`, `list_open_charts`, `get_chart_history`, `economic_calendar_list_values`, `economic_calendar_get_event_by_id`, `get_news_list`, `get_terminal_info`.
  - **4 Explicit Trade Tools (`TRADE_TOOLS`)**: `trade_send_market_order`, `trade_send_pending_order`, `trade_close_single_position`, `trade_delete_order`.

---

## Key Features

| Layer | Component | Capabilities |
| :--- | :--- | :--- |
| **01 · INPUT** | `SurvivalMetrics` | Symbol-scoped Balance, Equity, Floating USD/Pips, Daily Goal (`en-US`, idempotent Cent-to-USD) |
| **01 · INPUT** | `EconomyCalendarCard` | Current week Medium & High events in Hanoi time (`UTC+7`), dynamic flex height |
| **01 · INPUT** | `NewsHeadlinesCard` | Last week → today MT5 News subjects (`336h`, max `30`) in `UTC+7` |
| **02 · PROCESSING** | `AiRouterCard` | 4-provider switcher (`Claude`, `OpenAI`, `Gemini`, custom `AIProvider` OpenAI-compatible) |
| **02 · PROCESSING** | `AiResponseJsonCard` / `AiResponseTextCard` | Split JSON & Text cards, **live SSE `AI Thinking` stream**, live elapsed timer (`0.0s`) |
| **03 · OUTPUT** | `H1KeyframeChartCard` | Full-width responsive SVG H1 chart, 2-chunk fast loading (`24h` → `240h`), live Bid tick line, exact broker `digits` |
| **03 · OUTPUT** | `TradeExecutionCard` | **Limit Execution (SL/TP)**: `Limit đơn` / `Lưới Limit`, per-order `SL` & `TP` display, single cancel/close & `Đóng lưới` |
| **03 · OUTPUT** | `KeyframesQueue` | Auto `price_cross` trigger (MCP + Bridge), manual `+ Thêm` / `×`, hot-swap safe |

---

## Repository Map

```text
TradeWire/
├── README.md                          # Public overview & developer guide
├── AI_AGENT_PROTOCOL.md               # Machine-native AI-to-AI handoff specification
├── GEMINI.md                          # Domain & verification invariants
├── docs/
│   ├── TRADEWIRE_SPEC.md              # Functional & acceptance specification
│   └── assets/                        # Architecture & banner illustrations
├── shared/
│   └── strategy.schema.json           # Single Source of Truth JSON schema
├── mt5/
│   ├── Experts/TradeWire_EA.mq5       # All-in-One MQL5 EA v3.00 (grid + chart overlay)
│   └── Include/TradeWire_Json.mqh     # Lightweight MQL5 JSON parser/writer
├── src/                               # React 19 + TypeScript + Tailwind v4 frontend
│   ├── components/{chrome,input,processing,output}/
│   ├── lib/{ipc,format,time,news,journal,cockpitLogic}.ts
│   └── __tests__/{cockpit,acceptance}.test.tsx
└── src-tauri/                         # Rust + Tauri v2 + SQLite backend
    └── src/{commands,config,lib,state}.rs + {composer,mt5,db}/
```

---

## Domain Invariants

1. **Unified USD Units**: `equity`, `balance`, and `floating_usd` are always normalized to **USD** (Cent accounts divided by `100.0` **once**, guarded by `units_normalized: true`).
2. **Exness Gold Pip Size**: For `XAU` / `GOLD` symbols, **`$1.00 = 10 pips` (`pip_size = 0.10`)** regardless of `2` or `3` decimal digits.
3. **Preserve Broker Symbol Casing**: Never uppercase symbols (`XAUUSDc`, `XAUUSDm`, `BTCUSDc`).
4. **Exact Broker Decimals (`digits`)**: Read live from MT5 `list_open_charts` (`XAUUSDc`/`XAUUSDm` → `3` decimals, `BTCUSDc` → `2` decimals).
5. **US Number Formatting (`en-US`)**: `,` thousands and `.` decimals (`$13,177.84`, `3,587.557`).
6. **90/8/2 Monochrome-First UI**: 90% neutral dark surfaces (`#141518` / `#1D1E24` / `#18191E`), 8% high-contrast neutral CTA, 2% semantic accents (`emerald-400`, `amber-400`, `red-400`).

---

## Development & Build

```powershell
# Install frontend dependencies
npm install

# Run frontend unit & acceptance tests (16 tests)
npm test

# Typecheck & bundle frontend
npm run build

# Run Rust unit, acceptance, and M1 backend tests (33 tests)
Push-Location src-tauri; cargo test; Pop-Location

# Run live MT5 Demo E2E Limit SL/TP test (strictly guarded to account.type == "demo")
Push-Location src-tauri; cargo test -- --ignored live_demo_single_and_grid_trade_e2e --nocapture; Pop-Location

# Build standalone portable executable (src-tauri\target\release\tradewire.exe)
npx tauri build --no-bundle
```

---

## Security & Secrets Hygiene

- **Never commit** `.env`, API keys, or MT5 MCP Bearer tokens.
- Runtime settings are stored locally in `%LOCALAPPDATA%\com.tradewire.cockpit\tradewire.db` (release) or `data\tradewire.db` (dev), with keys masked in logs and UI responses.
- Live E2E trade tests include a hard assertion refusing execution unless `account.type == "demo"`.
