import { useState } from "react";
import { formatSymbolPrice, formatUsSignedUsd } from "../../lib/format";
import type {
  OpenPosition,
  PendingOrder,
  TradeActionResult,
} from "../../types/strategy";
import { Spinner } from "../chrome/Spinner";

interface TradeExecutionCardProps {
  symbol: string;
  digits?: number | null;
  connected: boolean;
  positions?: OpenPosition[];
  pendingOrders?: PendingOrder[];
  onPlaceSingle: (input: {
    side: "buy" | "sell";
    volume: number;
    price?: number | null;
    slPips?: number | null;
    tpPips?: number | null;
  }) => Promise<TradeActionResult | null>;
  onPlaceGrid: (input: {
    side: "buy" | "sell";
    volume: number;
    multiplier: number;
    levels: number;
    distancePips: number;
    slPips?: number | null;
    tpPips?: number | null;
  }) => Promise<TradeActionResult | null>;
  onCloseSingle: (ticket: string, symbol: string) => Promise<TradeActionResult | null>;
  onDeletePending: (ticket: string, symbol: string) => Promise<TradeActionResult | null>;
  onCloseGrid: (symbol: string) => Promise<TradeActionResult | null>;
}

export function TradeExecutionCard({
  symbol,
  digits = null,
  connected,
  positions = [],
  pendingOrders = [],
  onPlaceSingle,
  onPlaceGrid,
  onCloseSingle,
  onDeletePending,
  onCloseGrid,
}: TradeExecutionCardProps) {
  const [orderMode, setOrderMode] = useState<"single" | "grid">("single");
  const [side, setSide] = useState<"buy" | "sell">("buy");
  const [lotStr, setLotStr] = useState("0.01");
  const [priceStr, setPriceStr] = useState("");
  const [slPipsStr, setSlPipsStr] = useState("100");
  const [tpPipsStr, setTpPipsStr] = useState("50");
  const [levelsStr, setLevelsStr] = useState("3");
  const [distStr, setDistStr] = useState("50");
  const [multStr, setMultStr] = useState("1.3");
  const [submitting, setSubmitting] = useState(false);
  const [feedback, setFeedback] = useState<{ ok: boolean; text: string } | null>(null);

  const totalCount = positions.length + pendingOrders.length;

  const runAction = async (fn: () => Promise<TradeActionResult | null>) => {
    setSubmitting(true);
    setFeedback(null);
    try {
      const res = await fn();
      if (res) {
        setFeedback({ ok: res.ok, text: res.message });
      }
    } catch (err) {
      setFeedback({
        ok: false,
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleSubmit = () => {
    const volume = Number.parseFloat(lotStr);
    if (!Number.isFinite(volume) || volume < 0.01) {
      setFeedback({ ok: false, text: "Khối lượng tối thiểu 0.01 lot." });
      return;
    }
    const slPips = Number.parseInt(slPipsStr, 10) || 100;
    const tpPips = Number.parseInt(tpPipsStr, 10) || 50;
    if (orderMode === "single") {
      const parsedPrice = Number.parseFloat(priceStr);
      const price = Number.isFinite(parsedPrice) && parsedPrice > 0 ? parsedPrice : null;
      void runAction(() => onPlaceSingle({ side, volume, price, slPips, tpPips }));
      return;
    }
    const levels = Number.parseInt(levelsStr, 10) || 3;
    const distancePips = Number.parseInt(distStr, 10) || 50;
    const multiplier = Number.parseFloat(multStr) || 1.3;
    void runAction(() =>
      onPlaceGrid({ side, volume, multiplier, levels, distancePips, slPips, tpPips })
    );
  };

  return (
    <section className="panel rounded-lg p-2 flex flex-col gap-1.5 shrink-0">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <span className="text-[9.5px] uppercase tracking-wider text-zinc-400">
            Limit Execution (SL/TP)
          </span>
          <span className="text-[9px] font-mono-num text-zinc-500">
            {positions.length} mở · {pendingOrders.length} chờ
          </span>
        </div>

        <div className="flex items-center gap-0.5 bg-[#14151A] border border-white/8 rounded p-0.5 text-[9.5px]">
          <button
            type="button"
            onClick={() => setOrderMode("single")}
            className={`px-1.5 py-0.5 rounded transition cursor-pointer ${
              orderMode === "single"
                ? "bg-white/12 text-white font-medium"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            Limit đơn
          </button>
          <button
            type="button"
            onClick={() => setOrderMode("grid")}
            className={`px-1.5 py-0.5 rounded transition cursor-pointer ${
              orderMode === "grid"
                ? "bg-white/12 text-white font-medium"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            Lưới Limit
          </button>
        </div>
      </div>

      {/* Controls row */}
      <div className="flex items-center gap-1 flex-wrap">
        <div className="flex items-center gap-0.5 bg-[#14151A] border border-white/8 rounded p-0.5 text-[9.5px] font-mono-num">
          <button
            type="button"
            onClick={() => setSide("buy")}
            className={`px-1.5 py-0.5 rounded transition cursor-pointer ${
              side === "buy"
                ? "bg-white/12 text-emerald-400 font-semibold"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            BUY LIM
          </button>
          <button
            type="button"
            onClick={() => setSide("sell")}
            className={`px-1.5 py-0.5 rounded transition cursor-pointer ${
              side === "sell"
                ? "bg-white/12 text-red-400 font-semibold"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            SELL LIM
          </button>
        </div>

        <label className="flex items-center gap-1 bg-[#14151A] border border-white/8 rounded px-1.5 py-0.5 text-[9.5px] text-zinc-400">
          <span>Lot</span>
          <input
            type="number"
            step="0.01"
            min="0.01"
            value={lotStr}
            onChange={(e) => setLotStr(e.target.value)}
            className="w-11 bg-transparent text-zinc-100 font-mono-num text-[10px] outline-none"
          />
        </label>

        {orderMode === "single" && (
          <label className="flex items-center gap-1 bg-[#14151A] border border-white/8 rounded px-1.5 py-0.5 text-[9.5px] text-zinc-400">
            <span>Giá</span>
            <input
              type="number"
              step="0.1"
              placeholder="Auto"
              value={priceStr}
              onChange={(e) => setPriceStr(e.target.value)}
              className="w-16 bg-transparent text-zinc-100 font-mono-num text-[10px] outline-none placeholder:text-zinc-600"
            />
          </label>
        )}

        <label className="flex items-center gap-1 bg-[#14151A] border border-white/8 rounded px-1.5 py-0.5 text-[9.5px] text-zinc-400">
          <span>SL</span>
          <input
            type="number"
            min="20"
            step="10"
            value={slPipsStr}
            onChange={(e) => setSlPipsStr(e.target.value)}
            className="w-10 bg-transparent text-zinc-100 font-mono-num text-[10px] outline-none"
          />
        </label>

        <label className="flex items-center gap-1 bg-[#14151A] border border-white/8 rounded px-1.5 py-0.5 text-[9.5px] text-zinc-400">
          <span>TP</span>
          <input
            type="number"
            min="20"
            step="10"
            value={tpPipsStr}
            onChange={(e) => setTpPipsStr(e.target.value)}
            className="w-10 bg-transparent text-zinc-100 font-mono-num text-[10px] outline-none"
          />
        </label>

        {orderMode === "grid" && (
          <>
            <label className="flex items-center gap-1 bg-[#14151A] border border-white/8 rounded px-1.5 py-0.5 text-[9.5px] text-zinc-400">
              <span>Tầng</span>
              <input
                type="number"
                min="2"
                max="6"
                value={levelsStr}
                onChange={(e) => setLevelsStr(e.target.value)}
                className="w-7 bg-transparent text-zinc-100 font-mono-num text-[10px] outline-none"
              />
            </label>
            <label className="flex items-center gap-1 bg-[#14151A] border border-white/8 rounded px-1.5 py-0.5 text-[9.5px] text-zinc-400">
              <span>Dist</span>
              <input
                type="number"
                min="10"
                step="10"
                value={distStr}
                onChange={(e) => setDistStr(e.target.value)}
                className="w-10 bg-transparent text-zinc-100 font-mono-num text-[10px] outline-none"
              />
            </label>
            <label className="flex items-center gap-1 bg-[#14151A] border border-white/8 rounded px-1.5 py-0.5 text-[9.5px] text-zinc-400">
              <span>×</span>
              <input
                type="number"
                min="1"
                max="2"
                step="0.1"
                value={multStr}
                onChange={(e) => setMultStr(e.target.value)}
                className="w-8 bg-transparent text-zinc-100 font-mono-num text-[10px] outline-none"
              />
            </label>
          </>
        )}

        <button
          type="button"
          disabled={!connected || submitting}
          onClick={handleSubmit}
          className="ml-auto px-2.5 py-1 rounded bg-zinc-100 hover:bg-white disabled:opacity-50 text-zinc-950 text-[10px] font-semibold transition cursor-pointer inline-flex items-center gap-1"
        >
          {submitting && <Spinner className="w-2.5 h-2.5 text-zinc-950" />}
          <span>{orderMode === "single" ? "Đặt Limit" : "Đặt lưới"}</span>
        </button>

        <button
          type="button"
          disabled={!connected || submitting || totalCount === 0}
          onClick={() => void runAction(() => onCloseGrid(symbol))}
          className="px-2 py-1 rounded bg-[#22191B] hover:bg-red-500/20 disabled:opacity-40 text-red-400 border border-red-500/35 text-[10px] font-medium transition cursor-pointer"
        >
          Đóng lưới
        </button>
      </div>

      {feedback && (
        <div
          className={`text-[9.5px] px-2 py-1 rounded bg-[#14151A] border border-white/6 border-l-2 ${
            feedback.ok
              ? "border-l-emerald-400 text-zinc-200"
              : "border-l-red-400 text-red-300"
          }`}
        >
          {feedback.text}
        </div>
      )}

      {/* Active positions & pending orders list */}
      {totalCount > 0 && (
        <div className="space-y-1 max-h-[96px] overflow-y-auto pr-0.5">
          {positions.map((p) => (
            <div
              key={`pos-${p.ticket}`}
              className="flex items-center justify-between gap-2 text-[9.5px] font-mono-num bg-[#14151A] border border-white/6 rounded px-2 py-1"
            >
              <div className="flex items-center gap-1.5 min-w-0 truncate">
                <span
                  className={
                    p.side === "BUY" ? "text-emerald-400 font-semibold" : "text-red-400 font-semibold"
                  }
                >
                  {p.side}
                </span>
                <span className="text-zinc-200">{p.volume.toFixed(2)}</span>
                <span className="text-zinc-400">
                  @{formatSymbolPrice(p.price_open, p.symbol, digits)}
                </span>
                {p.sl && (
                  <span className="text-zinc-500">
                    SL:{formatSymbolPrice(p.sl, p.symbol, digits)}
                  </span>
                )}
                {p.tp && (
                  <span className="text-zinc-500">
                    TP:{formatSymbolPrice(p.tp, p.symbol, digits)}
                  </span>
                )}
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <span
                  className={
                    p.profit_usd > 0
                      ? "text-emerald-400"
                      : p.profit_usd < 0
                        ? "text-red-400"
                        : "text-zinc-400"
                  }
                >
                  {formatUsSignedUsd(p.profit_usd)}
                </span>
                <button
                  type="button"
                  disabled={submitting}
                  onClick={() => void runAction(() => onCloseSingle(p.ticket, p.symbol))}
                  className="px-1.5 py-0.5 rounded bg-white/8 hover:bg-red-500/20 text-zinc-300 hover:text-red-300 text-[9px] transition cursor-pointer"
                >
                  Đóng
                </button>
              </div>
            </div>
          ))}

          {pendingOrders.map((o) => (
            <div
              key={`ord-${o.ticket}`}
              className="flex items-center justify-between gap-2 text-[9.5px] font-mono-num bg-[#14151A] border border-white/6 rounded px-2 py-1"
            >
              <div className="flex items-center gap-1.5 min-w-0 truncate">
                <span className="text-amber-400 uppercase">{o.order_type}</span>
                <span className="text-zinc-200">{o.volume.toFixed(2)}</span>
                <span className="text-zinc-300">
                  @{formatSymbolPrice(o.price_open, o.symbol, digits)}
                </span>
                {o.sl && (
                  <span className="text-zinc-500">
                    SL:{formatSymbolPrice(o.sl, o.symbol, digits)}
                  </span>
                )}
                {o.tp && (
                  <span className="text-zinc-500">
                    TP:{formatSymbolPrice(o.tp, o.symbol, digits)}
                  </span>
                )}
              </div>
              <button
                type="button"
                disabled={submitting}
                onClick={() => void runAction(() => onDeletePending(o.ticket, o.symbol))}
                className="px-1.5 py-0.5 rounded bg-white/8 hover:bg-white/14 text-zinc-300 text-[9px] transition cursor-pointer shrink-0"
              >
                Hủy
              </button>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
