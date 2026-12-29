# TradeWire — Đặc tả Kỹ thuật & Test Cases (Dev + QA)

- **Phiên bản:** MVP v1.0 (Anti-Chaos Edition) — 26/12/2026
- **Nền tảng:** Windows 10/11 Desktop (Tauri v2 + Rust + React/TS) ↔ MetaTrader 5
- **Kiến trúc:** Sidecar Cockpit (~400×760, **không chart**) + MT5 Overlay Indicator
- **Nguồn gộp:** `CLIENT_DOC.md` (handoff/test) + `ARCHITECTURE.md` (kiến trúc). Mục 9 liệt kê điểm lệch giữa spec và code hiện tại.

## Mục lục
1. Tổng quan & nguyên tắc Anti-Chaos
2. Cấu trúc thư mục
3. Kiến trúc & luồng dữ liệu
4. Hợp đồng JSON (Single Source of Truth)
5. Composer Agent Engine: Trigger, Inputs, LLM, Guardrails
6. Task breakdown theo Phase
7. SQLite schema
8. Test Cases (QA & Acceptance)
9. Điểm lệch cần thống nhất (Spec vs Code)
10. Build & chạy nhanh

---

## 1. Tổng quan & nguyên tắc Anti-Chaos

Mục tiêu: app Desktop siêu nhẹ (~10–15MB) tự tìm & kết nối (wire) với MT5 local, chạy song song cửa sổ MT5 để điều phối vùng DCA Martingale bằng AI (Composer Agent Engine) kết hợp lớp chặn cứng (Guardrails).

Quy tắc cắt gọn MVP v1.0:
- [x] Không nhúng biểu đồ nến trong app Tauri (dùng chart gốc MT5).
- [x] 1 Primary Model (`gemini-4-helium`) + 1 Fallback/Conservative Guardrail. UI switcher Opus/Deepseek để v1.1 hoặc disabled.
- [x] Chỉ **1 file JSON** `strategy_<login>.json` làm hợp đồng giữa Rust, React, EA và Overlay.
- [x] Bắt buộc **Atomic Write** (ghi `.tmp` rồi rename) để tránh file-lock Windows.

## 2. Cấu trúc thư mục

```
TradeWire/
├── src/                        # React + TS + Tailwind (Sidecar ~400x760)
│   ├── main.tsx, index.css, App.tsx
│   ├── components/
│   │   ├── TopBar.tsx            # MT5 Status, Mode (AUTO_PILOT/HITL/MANUAL)
│   │   ├── NewsGuardBanner.tsx   # Next HIGH NEWS + countdown UTC+7
│   │   ├── SurvivalMetrics.tsx   # Equity (BTC $4k Lock), Floating, Daily Goal
│   │   ├── VolumeCapLadder.tsx   # 0.02 | 0.09 | 0.30 | 0.51 | 0.68
│   │   ├── AiRouterCard.tsx      # Switcher AI & Analysis (VI)
│   │   ├── OverlayWireStatus.tsx # Thông số đang vẽ trên MT5
│   │   ├── KeyframesQueue.tsx    # Mốc price_cross / time_reached đang chờ
│   │   ├── ActionBar.tsx         # Compose | Manual | HOLD_GRID
│   │   ├── JournalPanel.tsx      # Nhật ký thay đổi (drawer)
│   │   └── OnboardingTour.tsx    # Popup hướng dẫn người mới (10 bước)
│   ├── lib/ipc.ts                # invoke() & listen()
│   ├── lib/journal.ts            # Lưu journal + cờ đã xem tour (localStorage)
│   └── types/strategy.ts
├── src-tauri/                  # Rust native backend
│   ├── Cargo.toml, tauri.conf.json (400x760, resizable:false)
│   ├── resources/              # TradeWire_EA.ex5, TradeWire_Overlay.ex5, TradeWire.tpl
│   └── src/
│       ├── main.rs, lib.rs, state.rs, commands.rs
│       ├── mt5/{detector,injector,bridge}.rs
│       ├── composer/{triggers,inputs,llm,guardrails}.rs
│       └── db/sqlite.rs          # data/tradewire.db
├── mt5/                        # Nguồn MQL5 (build ra .ex5 → copy vào resources/)
│   ├── Experts/TradeWire_EA.mq5
│   ├── Indicators/TradeWire_Overlay.mq5
│   └── Include/TradeWire_Json.mqh
├── shared/strategy.schema.json
├── docs/TRADEWIRE_SPEC.md      # (file này)
├── package.json, vite.config.ts, tsconfig.json
```

## 3. Kiến trúc & luồng dữ liệu

```
[MT5 terminal64.exe]
   │  EA ghi state.json (atomic)
   ▼
[Rust Bridge (notify)] ──► [AppState Arc<Mutex>] ──► [Tauri event → React Cockpit]
   │                              ▲
   ▼                              │
[Composer Engine] ────────────────┘
   1. Trigger Priority Queue
   2. Inputs (M5/H1 tuple nén, USD HIGH news)
   3. LLM (gemini-4-helium; fallback bảo thủ khi 429/5xx)
   4. Guardrails (cứng, chạy SAU AI)
   │  atomic write: strategy_<login>.json.tmp → rename
   ▼
[TradeWire_EA] ──AttachOverlayIfNeeded()──► [TradeWire_Overlay]
        └── ghi ack.json (theo revision) ──► Rust đối soát
```

## 4. Hợp đồng JSON (Single Source of Truth)

Đường dẫn: `<MT5_Data_Folder>\MQL5\Files\omt_bridge\strategy_<login>.json`

Payload theo CLIENT_DOC (bản handoff):

```jsonc
{
  "rev": 105,
  "mode": "AUTO_PILOT",           // AUTO_PILOT | HITL | MANUAL
  "ai_model": "Gemini 1.2s",
  "buy_zone": { "low": 3631.0, "high": 3635.5 },   // hoặc null
  "sell_zone": null,                               // hoặc { "low", "high" }
  "mode_ea": "am",                // am | duong
  "stoploss": -10000,             // đơn vị Cent (1 USD = 100 cent trên tk Cent)
  "volume": 0.02,
  "multiplier": 1.3,
  "distance": 120,                // >= 20 (HOLD_GRID >= 2000)
  "takeprofit": 25,               // luôn clamp [20, 200] pips
  "avg_buy": 3641.73,
  "avg_sell": null,
  "keyframes": [
    { "price": 3655.0, "dir": "SELL", "label": "Kháng cự H1" },
    { "price": 3622.0, "dir": "HOLD", "label": "HOLD_GRID 2000" }
  ],
  "news_guard": {
    "title": "USD CPI m/m",
    "impact": "HIGH",
    "event_time_utc": 1766674200, // Unix ts để MQL5 tự đếm ngược
    "pre_news_active": false,
    "min_distance": 120
  },
  "analysis_vi": "Đang giữ 0.09 lot buy quanh 3641.73. Đặt TP 25 pips."
}
```

File phụ: `state.json` (EA → Rust), `m5.json`, `h1.json` (nến), `ack.json` (EA trả revision đã nạp).

## 5. Composer Agent Engine

### 5.1 Thứ tự ưu tiên Trigger (chốt: 4 mức)
1. **MANUAL** (`/manual` từ app hoặc Telegram)
2. **ALARM** (`xauSumLots >= 0.51` → ép HOLD_GRID, dist=2000, xóa 2 zone)
3. **PRE_NEWS** (T-15m..T+15m tin USD HIGH → ép `distance >= 120`)
4. **KEYFRAME** (`price_cross` / `time_reached`)

> **Quy tắc:** mỗi lần chạm trigger, Composer **vẽ lại bộ keyframes mới** (queue cũ được thay; keyframe đã HIT chuyển trạng thái HIT). Keyframe `HOLD` chạy thẳng HOLD_GRID.

### 5.2 Inputs
- Nến M5/H1 tối đa 48 nến/khung, nén thành tuple/CSV (giảm ~50% token).
- Lịch kinh tế chỉ lấy `currency="USD"`, `impact="HIGH"` trong tuần hiện tại.

### 5.3 LLM
- Gọi `gemini-4-helium` (`thinkingLevel: LOW`, `temperature: 0.25`, response `application/json`).
- HTTP 429/5xx → **Conservative Fallback** (giữ/nới distance, không mở zone mới).

### 5.4 Guardrails (chạy sau AI, bắt buộc)
- Clamp `takeprofit` ∈ [20, 200] pips.
- `buy_zone == null && sell_zone == null` → ép `distance >= 2000` (HOLD_GRID).
- Keyframe `BUY` → xóa `sell_zone`; `SELL` → xóa `buy_zone`; `HOLD` → xóa cả 2, TP=20, dist=2000.
- `preNewsGuard.active` → ép `distance >= 120`.
- BTC reserve **$4,000** không được tính vào `xauAvailableEquity`.

| Quy tắc | Giá trị |
| --- | --- |
| takeprofit | [20, 200] pips |
| HOLD_GRID | zones=null, distance=2000, TP=20 |
| PRE_NEWS | distance ≥ 120 (T-15m..T+15m) |
| BTC Reserve Lock | $4,000 |
| Volume Cap Ladder | 0.02 \| 0.09 \| 0.30 \| 0.51 \| 0.68 |

## 6. Task breakdown theo Phase

### PHASE 1 — MT5 auto-detect, inject & bridge (Rust)
- **T1.1 detector.rs:** quét `terminal64.exe` (`sysinfo`); kiểm tra `/portable`; nếu Standard Install đọc `%APPDATA%\MetaQuotes\Terminal\*\origin.txt` và so khớp path để lấy Data Folder.
- **T1.2 injector.rs:** tạo `<DataFolder>\MQL5\Files\omt_bridge\`; copy `TradeWire_EA.ex5` → `MQL5\Experts\`, `TradeWire_Overlay.ex5` → `MQL5\Indicators\`, `TradeWire.tpl` → `MQL5\Profiles\Templates\`.
- **T1.3 bridge.rs:** `notify` lắng nghe `state.json`, `m5.json`, `h1.json`; `write_strategy_atomic()` ghi `.tmp` → `fs::rename`; kiểm tra `ack.json` khớp `revision`.

### PHASE 2 — MQL5 EA & Overlay (Method 1.C)
- **T2.1 TradeWire_Json.mqh:** mở file với `FILE_READ|FILE_SHARE_READ|FILE_SHARE_WRITE`; parse `revision`, `buy_zone`, `sell_zone`, `distance`, `takeprofit`, `keyframes[]`, `news_guard`.
- **T2.2 TradeWire_EA.mq5:** `OnInit()` gọi `AttachOverlayIfNeeded()` (kiểm tra `ChartIndicatorsTotal(0,0)`; chưa có `TradeWire_Overlay` thì `ChartIndicatorAdd(0,0,iCustom(...))`); `OnTimer(250ms)` đọc strategy theo revision mới, nạp vào engine DCA Martingale, ghi `ack.json`; ghi `state.json` atomic (`.tmp` → `FileMove`).
- **T2.3 TradeWire_Overlay.mq5:** `OnTimer(250ms)` đọc strategy, **chỉ vẽ lại khi `revision` đổi**; `OBJ_RECTANGLE` BUY_ZONE (xanh ngọc mờ, `BACK=true`) / SELL_ZONE (đỏ san hô mờ); `OBJ_HLINE`+`OBJ_TEXT` cho keyframes và avg_buy/avg_sell (màu hổ phách). HUD góc trên trái, 3 dòng:
  1. `OMT Rev #<rev> | <mode> | <ai_model>`
  2. `NEXT HIGH NEWS: <title> | T-HH:MM:SS` (= `event_time_utc - TimeGMT()`)
  3. `GUARD: Pre-News Off` / `[PRE-NEWS ACTIVE: DIST >= 120]`
  
  Dòng 2 đổi `clrOrange` khi diff ∈ [-900s, +900s].

### PHASE 3 — Composer Engine & Guardrails (Rust)
- T3.1 `triggers.rs` (mục 5.1) · T3.2 `inputs.rs` (5.2) · T3.3 `llm.rs` (5.3) · T3.4 `guardrails.rs` (5.4).

### PHASE 4 — Tauri Sidecar UI
- **T4.1** `tauri.conf.json`: 400×760, dark `#0B0D10`.
- **T4.2** Layout Institutional Dark Cockpit: TopBar (status, login, dropdown mode) · NewsGuardBanner (tên tin, badge HIGH, countdown tabular-nums) · SurvivalMetrics (Equity BTC $4k Lock, Floating, Daily Goal 145/200c) · VolumeCapLadder · AiRouterCard · OverlayWireStatus (buy/sell zone, distance, TP, mode/vol, SL + Sync Flash) · KeyframesQueue · ActionBar.
- **T4.3** IPC `commands.rs`: nút UI → triggers/guardrails → ghi JSON → cập nhật UI.
- **T4.4 Pin:** icon ghim (pushpin). Chưa ghim = outline, nghiêng 45°; đang ghim = đặc, thẳng đứng, nền xanh, `aria-pressed`. Bấm bật/tắt `alwaysOnTop`.
- **T4.5 Journal:** nút sổ tay trên TopBar mở drawer, liệt kê mới nhất trước (giờ UTC+7, rev, loại, lý do). Loại: `COMPOSE`, `HOLD_GRID`, `MANUAL`, `MODE`, `AI`, `KEYFRAME`, `SYSTEM`. Ghi mỗi khi `rev` đổi, keyframe chuyển HIT, ghim/bỏ ghim, đổi AI provider. Lưu `localStorage` (`tradewire.journal.v1`, tối đa 200 mục); nút Xóa. Backend ghi song song bảng `events` (SQLite).
- **T4.6 Onboarding:** popup hướng dẫn 10 bước (chào mừng → TopBar → News → Metrics → Ladder → AI → Overlay → Keyframes → Actions → Journal), làm nổi bật từng khu vực. Tự mở ở lần chạy đầu; cờ `tradewire.onboarding.v1`. Nút `?` mở lại bất kỳ lúc nào; có Bỏ qua / Quay lại / Tiếp.

## 7. SQLite (`data/tradewire.db`)
- `strategies(id, rev, login, payload_json, model_used, latency_ms, trigger_kind, created_at)`
- `keyframes(id, login, trigger_type, price, time_utc, action, note, status, created_at)`
- `hits(id, keyframe_id, hit_price, hit_at)`
- `events(id, level, source, message, payload_json, created_at)`

## 8. Test Cases (QA & Acceptance)

### Nhóm A — Auto-detect, inject & auto-attach
| ID | Điều kiện / Thực hiện | Kỳ vọng |
| --- | --- | --- |
| TC-A01 | MT5 cài `C:\Program Files\...`; khởi động TradeWire | Tìm đúng process, map đúng `origin.txt`, TopBar hiện chấm xanh "MT5 Connected" trong ≤ 2s |
| TC-A02 | Chạy `terminal64.exe /portable`; khởi động TradeWire | Lấy đúng Data Folder cạnh `terminal64.exe`, không nhầm `%APPDATA%` |
| TC-A03 | Kéo `TradeWire_EA.ex5` vào XAUUSD M5; đổi M5→H1→M15→M5 | Chỉ **1** instance `TradeWire_Overlay` trong Indicator List |

### Nhóm B — Visual overlay & news countdown
| ID | Điều kiện / Thực hiện | Kỳ vọng |
| --- | --- | --- |
| TC-B01 | Đổi JSON từ `buy_zone!=null, sell_zone=null` sang `buy_zone=null, sell_zone={3655,3662}` với revision mới | ≤ 500ms: BUY_ZONE biến mất, SELL_ZONE xuất hiện đúng giá, không che nến (`OBJPROP_BACK=true`) |
| TC-B02 | `event_time_utc` cách hiện tại 16 phút; quan sát HUD MT5 + Banner Tauri 2 phút | T-16m: chữ `clrSilver`, Pre-News Off. Qua T-15m (900s): tự đổi `clrOrange`, hiện `[PRE-NEWS GUARD]` trên MT5 và cảnh báo trên Sidecar. **Rust không ghi file JSON mỗi giây** |

### Nhóm C — Atomic write & concurrency
| ID | Thực hiện | Kỳ vọng |
| --- | --- | --- |
| TC-C01 | Script bắn 50 lần cập nhật revision liên tiếp (cách 100ms) khi EA và Overlay đọc 250ms/lần | Không lỗi file-lock, parse error, crash; cuối cùng `ack.json` = rev #50 |

### Nhóm D — Guardrails & Priority Queue
| ID | Điều kiện / Thực hiện | Kỳ vọng |
| --- | --- | --- |
| TC-D01 | AI trả `takeprofit=5` và `500` | Ép thành `20` và `200` |
| TC-D02 | `state.json` báo `xauSumLots=0.52` | Lập tức `buy_zone=null`, `sell_zone=null`, `distance=2000`, `takeprofit=20`; không phụ thuộc AI |
| TC-D03 | Đồng thời KEYFRAME_HIT(BUY), `/compose`, và ALARM_0.51 | ALARM_0.51 thắng, chốt HOLD_GRID (2000), **không** đặt buy_zone của keyframe |
| TC-D04 | Equity=$5,000, có lệnh BTCUSDc đang mở | `xauAvailableEquity=$1,000`; stoploss âm vượt $1,000 bị risk check chặn |
| TC-D05 | Ngắt mạng / giả lập HTTP 429 từ gemini-4-helium | App không treo, ghi log lỗi, bật Conservative Fallback (giữ/nới distance, không mở zone mới) |

### Nhóm E — UI Sidecar
| ID | Thực hiện | Kỳ vọng |
| --- | --- | --- |
| TC-E01 | Bấm lần lượt HOLD_GRID → Manual → Compose | HOLD_GRID: zones=null, distance=2000, TP=20, card nháy sync. Manual: dropdown về MANUAL, AI tạm dừng. Compose: đẩy yêu cầu mới vào hàng đợi, cập nhật revision |
| TC-E02 | Equity, Floating, News Timer đổi 10 lần/giây | Số không nhảy chiều ngang (tabular-nums), giữ đúng bố cục 400px |

### Nhóm F — Pin, Journal, Onboarding
| ID | Thực hiện | Kỳ vọng |
| --- | --- | --- |
| TC-F01 | Bấm icon ghim | Icon chuyển từ outline nghiêng sang đặc thẳng đứng nền xanh; cửa sổ luôn nổi; bấm lại trả về trạng thái cũ |
| TC-F02 | Xóa `localStorage`, mở app lần đầu | Popup hướng dẫn tự mở ở bước 1; mỗi bước highlight đúng khu vực; Bỏ qua/Hoàn tất không hiện lại khi mở lần sau |
| TC-F03 | Bấm `?` | Tour mở lại từ bước 1 |
| TC-F04 | Bấm Compose, HOLD_GRID, đổi mode | Journal thêm đúng 1 mục cho mỗi hành động (đúng loại, đúng rev, không trùng) |
| TC-F05 | Keyframe bị chạm | Journal có mục `KEYFRAME` + 1 mục cho rev mới do compose lại |
| TC-F06 | Đóng/mở lại app | Journal còn nguyên; nút Xóa làm trống |

### Nhóm G — Settings / Config Panel (Auto-Fill)
| ID | Thực hiện | Kỳ vọng |
| --- | --- | --- |
| TC-G01 | Mở Settings từ icon bánh răng trên TopBar | Tự động điền cấu hình từ `app_settings` (SQLite) → `ENV` (`GEMINI_API_KEY`, `TRADEWIRE_GEMINI_MODEL`) → giá trị mặc định / trạng thái live |
| TC-G02 | Có `terminal64.exe` đang chạy | Hiển thị danh sách instance gồm PID, nhãn `STD`/`PORTABLE`, Data Folder; hỗ trợ chọn pin instance hoặc nhập Manual Path và nút Inject |
| TC-G03 | Bấm `Test key` khi key rỗng / sai | Trả thông báo lỗi rõ ràng, không treo UI |
| TC-G04 | Đổi `symbol`, `daily_goal_cents`, `ai_provider` và bấm `Lưu cấu hình`, restart app | Mở lại Settings vẫn giữ nguyên giá trị đã lưu; API key **không** xuất hiện trong SQLite `events` hay Journal |

## 9. Quyết định đã chốt & điểm còn lệch

**Đã chốt (đã áp vào code):**
1. Tên trường revision: **`rev`**.
2. `stoploss` đơn vị **cent** (vd `-10000`).
3. Thư mục bridge: **`MQL5\Files\omt_bridge\`** (Rust, EA, Overlay đều dùng).
4. **4 mức trigger**; mỗi lần chạm trigger vẽ lại keyframes mới.
5. **Hỗ trợ `/portable`** (detector lấy Data Folder cạnh `terminal64.exe`).

Các dòng 1, 4, 8, 10, 17 trong bảng dưới đã xử lý; các dòng còn lại **chưa quyết định**, code giữ nguyên.

Code scaffold ban đầu viết theo `ARCHITECTURE.md`/`shared/strategy.schema.json`, còn `CLIENT_DOC` (handoff) khác ở các điểm sau. **Đề xuất: lấy CLIENT_DOC làm chuẩn**, rồi cập nhật schema và code.

| # | Hạng mục | Spec (CLIENT_DOC) | Code hiện tại |
| --- | --- | --- | --- |
| 1 | Tên trường revision | `revision` | `rev` |
| 2 | Chế độ EA | `mode_ea`: `am \| duong` | `order_mode`: `am/pm/buy_only/...` |
| 3 | Volume/multiplier | `volume`, `multiplier` | `lot_base`, `lot_multiplier` |
| 4 | Stoploss | Cent (vd `-10000`) | USD (vd `-100`) |
| 5 | Keyframes | `{price, dir, label}` | `{id, trigger_type, action, note, status...}` |
| 6 | News | `news_guard{event_time_utc: unix, pre_news_active, min_distance}` | `pre_news_guard: bool` + `next_news` ngoài JSON |
| 7 | Avg line | `avg_buy`, `avg_sell` | chưa có |
| 8 | Thư mục bridge | `MQL5\Files\omt_bridge\` | `MQL5\Files\` |
| 9 | Ack | `ack.json` theo revision | chưa có |
| 10 | Trigger | 6 mức (thêm HANDLE_0.30, PROBE_0.09, ALARM theo lot) | 4 mức |
| 11 | Pre-news window | T-15m..T+15m | chỉ T-15m |
| 12 | Poll interval | 250ms | 400ms |
| 13 | HUD | góc trên trái, 3 dòng | góc phải trên, 1 dòng |
| 14 | Nến M5/H1 | tối đa 48, tuple/CSV | `inputs.rs` đang trả mảng rỗng |
| 15 | Gemini | `thinkingLevel LOW`, temp 0.25, JSON mime | chưa set |
| 16 | Guardrails | zones null → dist ≥ 2000; keyframe BUY/SELL/HOLD; BTC reserve trong `xauAvailableEquity` | mới clamp TP, HOLD_GRID, pre-news |
| 17 | `/portable` | bắt buộc hỗ trợ | detector chỉ dùng `%APPDATA%` |

## 10. Build & chạy nhanh
```powershell
npm install
npm run build          # tsc --noEmit && vite build (đã pass)
npm run tauri dev      # cần Rust toolchain; GEMINI_API_KEY tùy chọn
```
Biên dịch `mt5/*.mq5` bằng MetaEditor, copy `.ex5` vào `src-tauri/resources/`.
