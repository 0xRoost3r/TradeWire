---
description: TradeWire Exness broker, Cent-to-USD normalization, symbol, and US number formatting invariants
---

# TradeWire Domain Invariants

- **Unified USD units**: `equity`, `balance`, and `floating_usd` must always be stored, transmitted, and displayed in **USD**.
- **Cent account detection**: Treat an account as Cent when `ACCOUNT_CURRENCY` (uppercased) is one of `USC`, `CNT`, `USX`, `EUC`, `EURC`, `GBPC`, contains `CENT`, **or** when the MT5 symbol has Exness's lowercase `'c'` suffix (e.g. `XAUUSDc`, `BTCUSDc`, length >= 7).
- **Idempotent Cent-to-USD conversion**: Divide Cent `equity`, `balance`, and `floating_usd` by `100.0` exactly **once**. MQL5 (`TradeWire_EA.mq5`) emits `"units_normalized": true` in `state.json`; Rust (`bridge::normalize_snapshot_to_usd`) must never divide again when `units_normalized == Some(true)`.
- **Exness Gold pip size**: For `XAU` / `GOLD` symbols on Exness Broker, **`$1.00 = 10 pips`** (`pip_size = 0.10`), regardless of whether `_Digits` is `2` or `3`. Never derive Gold pip size from `10 * _Point` or `_Point`.
- **Preserve broker symbol casing**: Never call `.to_uppercase()` on trading symbols during sanitization or normalization — lowercase suffixes like `XAUUSDc` and `BTCUSDc` are significant.
- **Stoploss & Daily Goal**: `stoploss` and `daily_pnl_cents` / `daily_goal_cents` remain in **cents** (negative for stoploss, e.g. `-10000` = `-$100`).
- **US number formatting (`en-US`)**: Always format displayed numbers using **`,` for thousands** and **`.` for decimals** (e.g., `value.toLocaleString("en-US", ...)` → `$13,177.84`, `10,000c`, `3,641.73`). Never use `vi-VN` or `.` thousands / `,` decimal formatting.
- **Always rebuild standalone/portable binary**: After finishing any new feature or code edit (once tests pass), rebuild the standalone executable with `npx tauri build --no-bundle` so `src-tauri\target\release\tradewire.exe` (and the Desktop shortcut `TradeWire.lnk`) always runs the latest version.
- **UI 90/8/2 Monochrome-First rule (anti-AI-slop)**: Keep ~90% of the cockpit UI neutral monochrome (`#141518` canvas, `#1D1E24` cards, `#18191E` chrome, `white/8` hairlines, `#F4F4F5`/`#A1A1AA` text) — never wrap normal cards, dropdowns, ladder cells, tabs, or badges in glowing tinted boxes (`bg-*-500/15 border-*-500/40`). Use ~8% high-contrast neutral for the primary CTA (`bg-zinc-100 text-zinc-950`) and active selection (`bg-white/12 text-white`). Reserve ~2% semantic color (`emerald-400`, `amber-400`, `red-400`) strictly for status dots, 2px left alert accents, profit/loss numbers (`0.00` stays neutral), `BUY`/`SELL`/`HOLD` text, and the emergency `HOLD_GRID` button.
- **Evidence-based verification (no unverified claims)**:
  - **Match real payloads, never guess**: When parsing external API / MCP / MT5 responses, inspect the actual live payload/enum strings (e.g. `"Medium importance"` vs `"Moderate importance"`) before writing match logic or unit tests.
  - **Verify UI & chart output visually**: For UI, tooltip, badge, or MT5 chart overlay changes, check actual rendered screenshots for clipping, overlap, and tooltip-vs-label consistency — never declare visual fixes done from unit tests alone.
  - **Report only verified facts**: Run fresh checks (`npm test`, `npm run build`, `cargo test`, `npx tauri build --no-bundle`) **after** the final edit and cite exact results. Explicitly call out anything not verified end-to-end (live MT5 runtime, real API call, or visual state) instead of assuming it works.
  - **No fake E2E claims**: Never call a test "E2E" if it bypasses the real runtime entry loop or forces a dead/fallback endpoint (e.g. `127.0.0.1:9`). Label mocked/fallback tests accurately as unit tests, and audit real production edge cases (e.g. `0 open positions`, `MANUAL` mode, live DB state) before declaring a bug fixed.
- **FPT AI Factory (Token API) endpoint**: For `FPT_AI_API_KEY`, use the OpenAI-compatible base URL `https://token-api.fpt.ai/v1` (NOT `https://mkp-api.fptcloud.com/v1`, which rejects Token API keys with HTTP 401) and provider-prefixed model IDs such as `Alibaba:DeepSeek-V4.1-Flash`.
