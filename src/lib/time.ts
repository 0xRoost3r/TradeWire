const HANOI_OFFSET_MS = 7 * 60 * 60 * 1000;

/**
 * Formats an MT5 UTC ISO timestamp (e.g. "2026-12-30T14:45:00" or with Z)
 * into Asia/Ho_Chi_Minh (UTC+7) as "MM-DD HH:MM".
 */
export function formatHanoiDateTime(raw: string): string {
  if (!raw) return "";
  const trimmed = raw.trim();
  const hasTz = /[zZ]$|[+-]\d{2}:\d{2}$/.test(trimmed);
  const normalized = hasTz ? trimmed : `${trimmed}Z`;
  const ms = Date.parse(normalized);
  if (Number.isNaN(ms)) {
    return trimmed.length >= 16
      ? `${trimmed.slice(5, 10)} ${trimmed.slice(11, 16)}`
      : trimmed;
  }
  const shifted = new Date(ms + HANOI_OFFSET_MS);
  const mm = String(shifted.getUTCMonth() + 1).padStart(2, "0");
  const dd = String(shifted.getUTCDate()).padStart(2, "0");
  const hh = String(shifted.getUTCHours()).padStart(2, "0");
  const min = String(shifted.getUTCMinutes()).padStart(2, "0");
  return `${mm}-${dd} ${hh}:${min}`;
}
