import { useState } from "react";
import { formatSymbolPrice, getSymbolDigits } from "../../lib/format";
import type { AddKeyframeInput } from "../../lib/ipc";
import type { Keyframe, KeyframeAction } from "../../types/strategy";

interface KeyframesQueueProps {
  keyframes: Keyframe[];
  symbol?: string;
  digits?: number | null;
  defaultPrice?: number;
  onAddKeyframe?: (input: AddKeyframeInput) => void | Promise<void>;
  onDeleteKeyframe?: (id: string) => void | Promise<void>;
}

function formatTimeTarget(timeUtc: string | null): string {
  if (!timeUtc) return "—";
  const parsed = Date.parse(timeUtc);
  if (Number.isFinite(parsed)) {
    const iso = new Date(parsed).toISOString();
    return `${iso.slice(11, 16)} UTC`;
  }
  if (timeUtc.length >= 16) {
    return `${timeUtc.slice(11, 16)} UTC`;
  }
  return timeUtc;
}

export function KeyframesQueue({
  keyframes,
  symbol,
  digits = null,
  defaultPrice,
  onAddKeyframe,
  onDeleteKeyframe,
}: KeyframesQueueProps) {
  const symDigits = getSymbolDigits(symbol, digits);
  const pending = keyframes.filter((k) => k.status === "PENDING");
  const [adding, setAdding] = useState(false);
  const [priceStr, setPriceStr] = useState(
    defaultPrice && defaultPrice > 0 ? defaultPrice.toFixed(symDigits) : ""
  );
  const [action, setAction] = useState<KeyframeAction>("SELL");
  const [note, setNote] = useState("");
  const [err, setErr] = useState<string | null>(null);

  const toggleAdd = () => {
    if (!adding && !priceStr && defaultPrice && defaultPrice > 0) {
      setPriceStr(defaultPrice.toFixed(2));
    }
    setErr(null);
    setAdding((v) => !v);
  };

  const handleSubmit = async () => {
    const p = parseFloat(priceStr.replace(/,/g, "").trim());
    if (!Number.isFinite(p) || p <= 0) {
      setErr("Giá không hợp lệ");
      return;
    }
    setErr(null);
    await onAddKeyframe?.({
      triggerType: "price_cross",
      price: p,
      timeUtc: null,
      action,
      note: note.trim() || (action === "SELL" ? "Kháng cự" : action === "BUY" ? "Hỗ trợ" : "Mốc cảnh báo"),
    });
    setNote("");
    setAdding(false);
  };

  return (
    <section className="panel rounded-lg p-2 space-y-1">
      <div className="flex items-center justify-between">
        <span className="text-[10px] uppercase tracking-wider text-neutral-400">
          Keyframes Queue (MT5 Lines)
        </span>
        <div className="flex items-center gap-1.5">
          <span className="text-[10px] font-mono-num text-neutral-500">
            {pending.length} pending
          </span>
          {onAddKeyframe && (
            <button
              type="button"
              onClick={toggleAdd}
              title="Thêm keyframe mới"
              aria-label="Thêm keyframe"
              className={`text-[10px] font-medium px-1.5 py-0.2 rounded border transition cursor-pointer ${
                adding
                  ? "border-white/20 text-white bg-white/12"
                  : "border-white/12 text-zinc-200 bg-white/6 hover:bg-white/12"
              }`}
            >
              {adding ? "Hủy" : "+ Thêm"}
            </button>
          )}
        </div>
      </div>

      {adding && (
        <div className="bg-[#0D1015] border border-emerald-500/35 rounded p-1.5 space-y-1">
          <div className="grid grid-cols-12 gap-1">
            <input
              type="text"
              inputMode="decimal"
              value={priceStr}
              onChange={(e) => setPriceStr(e.target.value)}
              placeholder="Giá"
              aria-label="Giá keyframe"
              className="col-span-4 rounded bg-[#151921] border border-[#232934] px-1.5 py-0.5 text-[10px] font-mono-num text-neutral-100 outline-none focus:border-emerald-500/50"
            />
            <select
              value={action}
              onChange={(e) => setAction(e.target.value as KeyframeAction)}
              aria-label="Hành động keyframe"
              className="col-span-3 rounded bg-[#151921] border border-[#232934] px-1 py-0.5 text-[10px] font-mono-num text-neutral-200 outline-none"
            >
              <option value="SELL">SELL</option>
              <option value="BUY">BUY</option>
              <option value="HOLD">HOLD</option>
              <option value="COMPOSE">COMPOSE</option>
            </select>
            <input
              type="text"
              value={note}
              onChange={(e) => setNote(e.target.value)}
              placeholder="Ghi chú"
              aria-label="Ghi chú keyframe"
              className="col-span-3 rounded bg-[#151921] border border-[#232934] px-1.5 py-0.5 text-[10px] text-neutral-200 outline-none focus:border-emerald-500/50"
            />
            <button
              type="button"
              onClick={handleSubmit}
              className="col-span-2 rounded bg-emerald-500/20 border border-emerald-500/50 text-[10px] font-semibold text-emerald-300 hover:bg-emerald-500/30 cursor-pointer"
            >
              Lưu
            </button>
          </div>
          {err && <div className="text-[9.5px] text-red-400">{err}</div>}
        </div>
      )}

      {pending.length === 0 ? (
        <div className="text-[10.5px] text-zinc-500 bg-[#14151A] border border-white/6 rounded px-2 py-1">
          Không có mốc price_cross / time_reached đang chờ
        </div>
      ) : (
        <div className="space-y-1 max-h-[140px] overflow-y-auto pr-0.5">
          {pending.map((kf) => {
            const isHold = kf.action === "HOLD";
            const isBuy = kf.action === "BUY";
            const isTime = kf.trigger_type === "time_reached";
            const badgeColor = isHold
              ? "text-red-400"
              : isBuy
                ? "text-emerald-400"
                : "text-amber-400";
            const symbol = isTime ? "⏱" : isHold ? "▼" : isBuy ? "◆" : "▲";
            const targetLabel = isTime
              ? formatTimeTarget(kf.time_utc)
              : kf.price !== null
                ? formatSymbolPrice(kf.price, symbol, digits)
                : "—";

            return (
              <div
                key={kf.id}
                className="flex items-center justify-between gap-2 text-[10.5px] bg-[#14151A] border border-white/6 rounded px-2 py-1"
              >
                <div className="flex items-center gap-1.5 min-w-0">
                  <span className={badgeColor} aria-hidden="true">
                    {symbol}
                  </span>
                  <span className="text-[8.5px] font-mono-num px-1 rounded bg-[#151921] border border-[#232934] text-neutral-400 uppercase shrink-0">
                    {isTime ? "TIME" : "PRICE"}
                  </span>
                  <span className="font-mono-num text-neutral-200 shrink-0">
                    {targetLabel}
                  </span>
                  <span className={`text-[9.5px] font-semibold shrink-0 ${badgeColor}`}>
                    {kf.action}
                  </span>
                </div>
                <div className="flex items-center gap-1.5 min-w-0">
                  <span className="text-[10px] text-neutral-400 truncate max-w-[110px]">
                    {kf.note}
                  </span>
                  {onDeleteKeyframe && (
                    <button
                      type="button"
                      onClick={() => onDeleteKeyframe(kf.id)}
                      title="Xóa keyframe"
                      aria-label={`Xóa keyframe ${targetLabel}`}
                      className="text-neutral-500 hover:text-red-400 text-[11px] leading-none px-0.5 cursor-pointer shrink-0"
                    >
                      ×
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
