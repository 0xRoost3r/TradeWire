import {
  formatSymbolPrice,
  formatUsInt,
  formatUsSignedUsd,
  formatUsUsd,
} from "../../lib/format";
import type { Mt5AccountSnapshot } from "../../types/strategy";

interface SurvivalMetricsProps {
  account: Mt5AccountSnapshot;
  btcReserveLock: number;
  avgBuy?: number | null;
  avgSell?: number | null;
}

export function SurvivalMetrics({
  account,
  avgBuy,
  avgSell,
}: SurvivalMetricsProps) {
  const goalPct = Math.min(
    100,
    Math.max(
      0,
      account.daily_goal_cents > 0
        ? (account.daily_pnl_cents / account.daily_goal_cents) * 100
        : 0
    )
  );
  const effectiveAvgBuy = avgBuy ?? account.avg_buy ?? null;
  const effectiveAvgSell = avgSell ?? account.avg_sell ?? null;

  return (
    <section className="space-y-1">
      <div className="grid grid-cols-3 gap-1.5">
        <div className="panel rounded-lg p-2">
          <div className="flex items-center justify-between">
            <span className="text-[9.5px] text-neutral-400 uppercase tracking-wider">
              Equity (USD)
            </span>
            {account.is_cent && (
              <span
                title="Tài khoản Cent đã tự động chuyển đổi sang USD"
                className="text-[7.5px] font-semibold px-1 rounded bg-white/8 text-zinc-300 border border-white/10"
              >
                C→$
              </span>
            )}
          </div>
          <div className="font-mono-num text-[13.5px] font-semibold text-white leading-tight mt-0.5">
            {formatUsUsd(account.equity, 2)}
          </div>
          <div className="text-[9px] font-mono-num text-neutral-400 mt-0.5 leading-tight space-y-0.5">
            <div className="truncate">
              Bal {formatUsUsd(account.balance, 2)}
            </div>
            <div className="text-neutral-500 truncate">
              {account.symbol || "EA Symbol"}
            </div>
          </div>
        </div>

        <div className="panel rounded-lg p-2">
          <div className="text-[9.5px] text-neutral-400 uppercase tracking-wider">
            Floating
          </div>
          <div
            className={`font-mono-num text-[13.5px] font-semibold leading-tight mt-0.5 ${
              account.floating_usd < 0
                ? "text-red-400"
                : account.floating_usd > 0
                  ? "text-emerald-400"
                  : "text-zinc-100"
            }`}
          >
            {formatUsSignedUsd(account.floating_usd, 2)}
          </div>
          <div
            className={`text-[9.5px] font-mono-num mt-0.5 ${
              account.floating_usd < 0
                ? "text-red-400/80"
                : account.floating_usd > 0
                  ? "text-emerald-400/80"
                  : "text-zinc-400"
            }`}
            title="Exness Broker: $1.00 = 10 pips (1 pip = 0.10)"
          >
            {account.floating_pips > 0 ? "+" : ""}
            {formatUsInt(account.floating_pips)} pips
          </div>
        </div>

        <div className="panel rounded-lg p-2">
          <div className="text-[9.5px] text-neutral-400 uppercase tracking-wider">
            Daily Goal
          </div>
          <div className="font-mono-num text-[13.5px] font-semibold text-white leading-tight mt-0.5">
            {formatUsInt(account.daily_pnl_cents)}
            <span className="text-neutral-500 text-[10.5px]">
              /{formatUsInt(account.daily_goal_cents)}c
            </span>
          </div>
          <div className="w-full h-1 bg-white/8 rounded-full mt-1.5 overflow-hidden">
            <div
              className="h-full bg-zinc-200 rounded-full transition-all duration-300"
              style={{ width: `${goalPct}%` }}
            />
          </div>
        </div>
      </div>

      {(effectiveAvgBuy !== null || effectiveAvgSell !== null) && (
        <div className="panel rounded-lg px-2.5 py-1 flex items-center justify-between text-[10px]">
          <span className="text-neutral-500 uppercase tracking-wider text-[9.5px]">
            Basket Avg
          </span>
          <div className="flex items-center gap-3 font-mono-num">
            {effectiveAvgBuy !== null && (
              <span className="text-emerald-400">
                BUY {formatSymbolPrice(effectiveAvgBuy, account.symbol, account.digits)}
              </span>
            )}
            {effectiveAvgSell !== null && (
              <span className="text-amber-400">
                SELL {formatSymbolPrice(effectiveAvgSell, account.symbol, account.digits)}
              </span>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
