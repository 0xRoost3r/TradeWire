import { useEffect, useRef, useState } from "react";
import { formatSymbolPrice } from "../../lib/format";
import type { CompactCandle, Keyframe } from "../../types/strategy";
import { Spinner } from "../chrome/Spinner";

interface H1KeyframeChartCardProps {
  symbol: string;
  digits?: number | null;
  bid: number;
  candles?: CompactCandle[];
  keyframes: Keyframe[];
  avgBuy?: number | null;
  avgSell?: number | null;
  loading?: boolean;
}

function actionColor(action: Keyframe["action"]): string {
  if (action === "BUY") return "#34d399";
  if (action === "SELL") return "#f87171";
  return "#fbbf24";
}

export function H1KeyframeChartCard({
  symbol,
  digits = null,
  bid,
  candles = [],
  keyframes,
  avgBuy = null,
  avgSell = null,
  loading = false,
}: H1KeyframeChartCardProps) {
  const fmtPrice = (value: number) => formatSymbolPrice(value, symbol, digits);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [chartWidth, setChartWidth] = useState(380);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const update = () => {
      const w = Math.floor(el.clientWidth);
      if (w > 120) setChartWidth(w);
    };
    update();
    const obs = new ResizeObserver(update);
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  const priceKeyframes = keyframes.filter(
    (k) => k.status === "PENDING" && typeof k.price === "number" && k.price > 0
  );

  const width = chartWidth;
  const height = 164;
  const padTop = 12;
  const padBottom = 10;
  const padLeft = 4;
  const padRight = 62;
  const plotW = Math.max(80, width - padLeft - padRight);
  const plotH = height - padTop - padBottom;

  const displayCandles: CompactCandle[] =
    candles.length > 0 && bid > 0
      ? candles.map((c, idx) =>
          idx === candles.length - 1
            ? [c[0], c[1], Math.max(c[2], bid), Math.min(c[3], bid), bid]
            : c
        )
      : candles;

  const prices: number[] = [];
  for (const c of displayCandles) {
    prices.push(c[2], c[3]); // high, low
  }
  for (const k of priceKeyframes) {
    if (k.price !== null) prices.push(k.price);
  }
  if (bid > 0) prices.push(bid);
  if (avgBuy && avgBuy > 0) prices.push(avgBuy);
  if (avgSell && avgSell > 0) prices.push(avgSell);

  const hasData = displayCandles.length > 0 && prices.length > 0;
  const rawMin = hasData ? Math.min(...prices) : 0;
  const rawMax = hasData ? Math.max(...prices) : 1;
  const span = Math.max(rawMax - rawMin, rawMax * 0.001, 0.01);
  const minP = rawMin - span * 0.08;
  const maxP = rawMax + span * 0.08;
  const toY = (p: number) =>
    padTop + ((maxP - p) / Math.max(maxP - minP, 1e-9)) * plotH;

  const stepX = displayCandles.length > 0 ? plotW / displayCandles.length : plotW;
  const bodyW = Math.max(2, Math.min(8, stepX * 0.65));

  return (
    <section className="panel rounded-lg p-2 flex flex-col gap-1 shrink-0 w-full">
      <div className="flex items-center justify-between">
        <span className="text-[9.5px] tracking-wider text-zinc-400">
          <span className="uppercase">Chart H1</span> ·{" "}
          <span className="text-zinc-200 font-medium">{symbol || "—"}</span>
        </span>
        <span className="text-[9.5px] font-mono-num text-zinc-200 inline-flex items-center gap-1.5">
          {bid > 0 && (
            <span className="relative flex h-1.5 w-1.5" aria-hidden="true">
              <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-75" />
              <span className="relative inline-flex rounded-full h-1.5 w-1.5 bg-emerald-400" />
            </span>
          )}
          <span>{bid > 0 ? fmtPrice(bid) : "—"}</span>
        </span>
      </div>

      {!hasData ? (
        loading ? (
          <div className="h-[156px] w-full flex flex-col items-center justify-center gap-2 bg-[#14151A] border border-white/6 rounded px-3">
            <div className="flex items-end gap-1.5 h-16">
              {[28, 44, 34, 52, 40, 58, 36, 48, 30, 42].map((h, idx) => (
                <div
                  key={idx}
                  className="w-2 rounded-sm tw-skeleton"
                  style={{ height: `${h}px` }}
                />
              ))}
            </div>
            <div className="flex items-center gap-1.5 text-[10px] text-zinc-400">
              <Spinner className="w-3 h-3 text-zinc-400" />
              <span>Đang tải nến H1 {symbol || ""}...</span>
            </div>
          </div>
        ) : (
          <div className="h-[156px] w-full flex items-center justify-center text-[10px] text-zinc-500 bg-[#14151A] border border-white/6 rounded px-2 text-center">
            Chưa có dữ liệu nến H1 (bật MT5 MCP để vẽ chart & keyframes)
          </div>
        )
      ) : (
        <div
          ref={containerRef}
          className="w-full bg-[#14151A] border border-white/6 rounded overflow-hidden"
        >
          <svg
            viewBox={`0 0 ${width} ${height}`}
            width="100%"
            height={height}
            preserveAspectRatio="none"
            className="w-full h-[164px] block"
            role="img"
            aria-label={`H1 chart for ${symbol}`}
          >
            {/* Subtle horizontal grid */}
            {[0.25, 0.5, 0.75].map((ratio) => {
              const y = padTop + plotH * ratio;
              const p = maxP - (maxP - minP) * ratio;
              return (
                <g key={ratio}>
                  <line
                    x1={padLeft}
                    y1={y}
                    x2={width - padRight}
                    y2={y}
                    stroke="rgba(255,255,255,0.06)"
                    strokeWidth={1}
                  />
                  <text
                    x={width - padRight + 4}
                    y={y + 3}
                    fill="#71717a"
                    fontSize={9}
                    fontFamily="Cascadia Mono, monospace"
                  >
                    {fmtPrice(p)}
                  </text>
                </g>
              );
            })}

            {/* Candlesticks */}
            {displayCandles.map((c, idx) => {
              const [, open, high, low, close] = c;
              const cx = padLeft + idx * stepX + stepX / 2;
              const up = close >= open;
              const clr = up ? "#34d399" : "#f87171";
              const yTop = toY(Math.max(open, close));
              const yBot = toY(Math.min(open, close));
              return (
                <g key={`${c[0]}-${idx}`}>
                  <line
                    x1={cx}
                    y1={toY(high)}
                    x2={cx}
                    y2={toY(low)}
                    stroke={clr}
                    strokeWidth={1}
                    strokeOpacity={0.85}
                  />
                  <rect
                    x={cx - bodyW / 2}
                    y={yTop}
                    width={bodyW}
                    height={Math.max(1.2, yBot - yTop)}
                    fill={clr}
                    fillOpacity={up ? 0.85 : 0.75}
                  />
                </g>
              );
            })}

            {/* Avg Buy / Sell reference lines */}
            {avgBuy && avgBuy > 0 && (
              <line
                x1={padLeft}
                y1={toY(avgBuy)}
                x2={width - padRight}
                y2={toY(avgBuy)}
                stroke="#d4d4d8"
                strokeDasharray="2 3"
                strokeWidth={1}
                strokeOpacity={0.7}
              />
            )}
            {avgSell && avgSell > 0 && (
              <line
                x1={padLeft}
                y1={toY(avgSell)}
                x2={width - padRight}
                y2={toY(avgSell)}
                stroke="#a1a1aa"
                strokeDasharray="2 3"
                strokeWidth={1}
                strokeOpacity={0.7}
              />
            )}

            {/* Live tick Bid line */}
            {bid > 0 && (
              <g>
                <line
                  x1={padLeft}
                  y1={toY(bid)}
                  x2={width - padRight}
                  y2={toY(bid)}
                  stroke="#f4f4f5"
                  strokeDasharray="2 2"
                  strokeWidth={1}
                  strokeOpacity={0.85}
                />
                <rect
                  x={width - padRight + 2}
                  y={toY(bid) - 6.5}
                  width={padRight - 4}
                  height={13}
                  rx={2}
                  fill="#f4f4f5"
                />
                <text
                  x={width - padRight + 5}
                  y={toY(bid) + 3}
                  fill="#09090b"
                  fontSize={8.5}
                  fontWeight="700"
                  fontFamily="Cascadia Mono, monospace"
                >
                  {fmtPrice(bid)}
                </text>
              </g>
            )}

            {/* Keyframe overlays */}
            {priceKeyframes.map((kf) => {
              const price = kf.price as number;
              const y = toY(price);
              const clr = actionColor(kf.action);
              const label = `${kf.action} ${fmtPrice(price)}`;
              const labelY = Math.max(padTop + 7, y - 3);
              const badgeW = Math.max(54, label.length * 5.6 + 6);
              return (
                <g key={kf.id}>
                  <line
                    x1={padLeft}
                    y1={y}
                    x2={width - padRight}
                    y2={y}
                    stroke={clr}
                    strokeDasharray="4 2"
                    strokeWidth={1.1}
                  />
                  <rect
                    x={padLeft + 2}
                    y={labelY - 8.5}
                    width={badgeW}
                    height={11}
                    rx={2}
                    fill="#14151A"
                    fillOpacity={0.88}
                  />
                  <text
                    x={padLeft + 5}
                    y={labelY}
                    fill={clr}
                    fontSize={8.5}
                    fontWeight="600"
                    fontFamily="Cascadia Mono, monospace"
                  >
                    {label}
                  </text>
                </g>
              );
            })}
          </svg>
        </div>
      )}
    </section>
  );
}
