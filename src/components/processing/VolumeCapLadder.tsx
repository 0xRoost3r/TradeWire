import {
  VOLUME_CAP_LADDER,
  VOLUME_TIER_LABELS,
} from "../../types/strategy";

interface VolumeCapLadderProps {
  tier: number;
  openLots: number;
}

export function VolumeCapLadder({ tier, openLots }: VolumeCapLadderProps) {
  const clampedTier = Math.min(VOLUME_CAP_LADDER.length - 1, Math.max(0, tier));
  const capValue = VOLUME_CAP_LADDER[clampedTier];
  const tierLabel = VOLUME_TIER_LABELS[clampedTier];

  return (
    <section className="panel rounded-lg p-2">
      <div className="flex items-center justify-between mb-1">
        <span className="text-[10px] uppercase tracking-wider text-neutral-400">
          Volume Cap Ladder
        </span>
        <span className="text-[10px] font-mono-num font-semibold px-1.5 py-0.5 rounded bg-white/8 text-zinc-200 border border-white/10">
          {tierLabel} • {openLots.toFixed(2)}/{capValue.toFixed(2)} lot
        </span>
      </div>

      <div className="grid grid-cols-5 gap-1 font-mono-num text-[10px] text-center">
        {VOLUME_CAP_LADDER.map((lot, idx) => {
          const isCurrent = idx === clampedTier;
          const isPassed = idx < clampedTier;
          const styleClass = isCurrent
            ? "bg-zinc-100 border-zinc-100 text-zinc-950 font-semibold"
            : isPassed
              ? "bg-white/8 border-white/12 text-zinc-200"
              : "bg-[#14151A] border-white/6 text-zinc-500";

          return (
            <div key={lot} className={`py-0.5 rounded border ${styleClass}`}>
              {lot.toFixed(2)}
            </div>
          );
        })}
      </div>
    </section>
  );
}
