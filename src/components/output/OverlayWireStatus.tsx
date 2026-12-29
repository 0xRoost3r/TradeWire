import { formatSymbolPrice, formatUsInt } from "../../lib/format";
import {
  getStrategyModeEa,
  getStrategyMultiplier,
  getStrategyVolume,
  type AckStatus,
  type PriceZone,
  type StrategyContract,
} from "../../types/strategy";

interface OverlayWireStatusProps {
  strategy: StrategyContract;
  digits?: number | null;
  ack?: AckStatus | null;
  lastSyncMs: number;
  overlayAttached: boolean;
  flashKey: number;
}

function formatZone(
  zone: PriceZone | null,
  symbol?: string,
  digits?: number | null
): string {
  if (!zone) return "null";
  return `${formatSymbolPrice(zone.low, symbol, digits)} – ${formatSymbolPrice(zone.high, symbol, digits)}`;
}

export function OverlayWireStatus({
  strategy,
  digits = null,
  ack = null,
  lastSyncMs,
  overlayAttached,
  flashKey,
}: OverlayWireStatusProps) {
  const syncSec = (lastSyncMs / 1000).toFixed(1);
  const modeEa = getStrategyModeEa(strategy);
  const volume = getStrategyVolume(strategy);
  const multiplier = getStrategyMultiplier(strategy);

  const hasAckError = ack?.status === "error";
  const isAckSynced =
    ack != null && ack.status === "ok" && ack.rev === strategy.rev;

  let ackBadgeText: string;
  let ackBadgeClass: string;

  if (hasAckError && ack) {
    ackBadgeText = `ACK Err #${ack.rev}`;
    ackBadgeClass = "text-red-400";
  } else if (isAckSynced && ack) {
    ackBadgeText = `ACK #${ack.rev} • ${syncSec}s`;
    ackBadgeClass = overlayAttached ? "text-emerald-400" : "text-amber-400";
  } else if (ack) {
    ackBadgeText = `ACK #${ack.rev} → #${strategy.rev}`;
    ackBadgeClass = "text-amber-400";
  } else if (overlayAttached) {
    ackBadgeText = `Synced ${syncSec}s`;
    ackBadgeClass = "text-emerald-400";
  } else {
    ackBadgeText = "Waiting EA...";
    ackBadgeClass = "text-amber-400";
  }

  return (
    <section
      key={flashKey}
      className={`panel rounded-lg p-2 space-y-1.5 transition ${
        flashKey > 0 ? "sync-flash" : ""
      }`}
    >
      <div className="flex items-center justify-between gap-2">
        <span className="text-[10px] uppercase tracking-wider text-neutral-400 font-mono-num">
          MT5 Overlay Wire (Rev #{strategy.rev})
        </span>
        <span
          className={`text-[10px] font-mono-num flex items-center gap-1 ${ackBadgeClass}`}
        >
          <span aria-hidden="true">●</span> {ackBadgeText}
        </span>
      </div>

      {hasAckError && ack?.error && (
        <div
          role="alert"
          className="text-[10.5px] text-red-300 bg-red-500/10 border border-red-500/30 rounded px-2 py-1"
        >
          MT5 ACK Error: {ack.error}
        </div>
      )}

      <div className="grid grid-cols-2 gap-x-3 gap-y-1 text-[10.5px]">
        <div className="flex justify-between">
          <span className="text-neutral-400">buy_zone</span>
          <span
            className={`font-mono-num font-medium ${
              strategy.buy_zone ? "text-emerald-400" : "text-neutral-500"
            }`}
          >
            {formatZone(strategy.buy_zone, strategy.symbol, digits)}
          </span>
        </div>

        <div className="flex justify-between">
          <span className="text-neutral-400">sell_zone</span>
          <span
            className={`font-mono-num font-medium ${
              strategy.sell_zone ? "text-amber-400" : "text-neutral-500"
            }`}
          >
            {formatZone(strategy.sell_zone, strategy.symbol, digits)}
          </span>
        </div>

        <div className="flex justify-between">
          <span className="text-neutral-400">distance</span>
          <span
            className={`font-mono-num ${
              strategy.hold_grid
                ? "text-red-400 font-semibold"
                : "text-neutral-200"
            }`}
          >
            {formatUsInt(strategy.distance)} pips
          </span>
        </div>

        <div className="flex justify-between">
          <span className="text-neutral-400">takeprofit</span>
          <span className="font-mono-num text-neutral-200">
            {formatUsInt(strategy.takeprofit)} pips
          </span>
        </div>

        <div className="flex justify-between">
          <span className="text-neutral-400">mode_ea / vol</span>
          <span className="font-mono-num text-neutral-200">
            {modeEa} • {volume.toFixed(2)}×{multiplier.toFixed(1)}
          </span>
        </div>

        <div className="flex justify-between">
          <span className="text-neutral-400">stoploss</span>
          <span
            className="font-mono-num text-red-400"
            title={
              Math.abs(strategy.stoploss) === 0
                ? "XAU Avail = $0 sau khi khóa BTC Lock nên guardrail kẹp stoploss về 0c (HOLD_GRID)."
                : undefined
            }
          >
            {Math.abs(strategy.stoploss) === 0
              ? "0c (Locked)"
              : `-${formatUsInt(Math.abs(strategy.stoploss))}c`}
          </span>
        </div>
      </div>
    </section>
  );
}
