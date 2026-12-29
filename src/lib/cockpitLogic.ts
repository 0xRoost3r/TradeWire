import { makeEntry, type JournalEntry, type JournalKind } from "./journal";
import { formatUsNumber } from "./format";
import type { CockpitState, StrategyContract } from "../types/strategy";

export interface PendingReason {
  kind: JournalKind;
  title: string;
}

export function computeStrategyJournalEntries(
  prev: StrategyContract,
  cur: StrategyContract,
  reason: PendingReason | null
): JournalEntry[] {
  const entries: JournalEntry[] = [];

  if (cur.rev !== prev.rev) {
    entries.push(
      makeEntry(
        reason?.kind ?? "AI",
        reason?.title ?? "Chiến lược tự cập nhật",
        cur.analysis_vi,
        cur.rev
      )
    );
  }

  for (const kf of cur.keyframes) {
    const old = prev.keyframes.find((k) => k.id === kf.id);
    if (kf.status === "HIT" && old && old.status !== "HIT") {
      const target =
        kf.trigger_type === "price_cross" && kf.price !== null
          ? formatUsNumber(kf.price, 2)
          : kf.time_utc ?? "";
      entries.push(
        makeEntry(
          "KEYFRAME",
          `Chạm mốc ${target} (${kf.action})`.trim(),
          kf.note,
          cur.rev
        )
      );
    }
  }

  return entries;
}

export function isCockpitStatePayload(
  value: StrategyContract | CockpitState | null | undefined
): value is CockpitState {
  return Boolean(value && typeof value === "object" && "strategy" in value && "account" in value);
}

export function applyHitlApprovePreview(prev: CockpitState): CockpitState {
  if (!prev.pending_proposal) return prev;
  const approved: StrategyContract = {
    ...prev.pending_proposal,
    rev: Math.max(prev.strategy.rev + 1, prev.pending_proposal.rev),
    updated_at: new Date().toISOString(),
  };
  return {
    ...prev,
    strategy: approved,
    pending_proposal: null,
    ai_status: "ready",
  };
}

export function applyHitlRejectPreview(prev: CockpitState): CockpitState {
  return {
    ...prev,
    pending_proposal: null,
  };
}
