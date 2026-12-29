export type JournalKind =
  | "COMPOSE"
  | "HOLD_GRID"
  | "MANUAL"
  | "MODE"
  | "AI"
  | "KEYFRAME"
  | "SYSTEM";

export interface JournalEntry {
  id: string;
  ts: number;
  kind: JournalKind;
  title: string;
  detail: string;
  rev: number;
}

const JOURNAL_KEY = "tradewire.journal.v1";
const TOUR_KEY = "tradewire.onboarding.v1";
const MAX_ENTRIES = 200;

export function loadJournal(): JournalEntry[] {
  try {
    const raw = localStorage.getItem(JOURNAL_KEY);
    return raw ? (JSON.parse(raw) as JournalEntry[]) : [];
  } catch {
    return [];
  }
}

export function saveJournal(entries: JournalEntry[]): void {
  try {
    localStorage.setItem(JOURNAL_KEY, JSON.stringify(entries.slice(0, MAX_ENTRIES)));
  } catch {
    // storage unavailable: journal stays in memory only
  }
}

export function makeEntry(
  kind: JournalKind,
  title: string,
  detail: string,
  rev: number
): JournalEntry {
  return {
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    ts: Date.now(),
    kind,
    title,
    detail,
    rev,
  };
}

export function hasSeenTour(): boolean {
  try {
    return localStorage.getItem(TOUR_KEY) === "1";
  } catch {
    return true;
  }
}

export function markTourSeen(): void {
  try {
    localStorage.setItem(TOUR_KEY, "1");
  } catch {
    // ignore
  }
}
