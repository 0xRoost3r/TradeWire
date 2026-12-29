/**
 * Shared US number formatting helpers (`en-US`: `,` thousands, `.` decimals).
 * See GEMINI.md domain invariants.
 */

export function formatUsNumber(value: number, decimals = 2): string {
  const safe = Number.isFinite(value) ? value : 0;
  return safe.toLocaleString("en-US", {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  });
}

export function formatUsInt(value: number): string {
  const safe = Number.isFinite(value) ? Math.round(value) : 0;
  return safe.toLocaleString("en-US", {
    maximumFractionDigits: 0,
  });
}

export function formatUsUsd(value: number, decimals = 2): string {
  const safe = Number.isFinite(value) ? value : 0;
  return `$${formatUsNumber(safe, decimals)}`;
}

export function formatUsSignedUsd(value: number, decimals = 2): string {
  const safe = Number.isFinite(value) ? value : 0;
  const sign = safe < 0 ? "-" : "+";
  return `${sign}$${formatUsNumber(Math.abs(safe), decimals)}`;
}

/**
 * Returns the exact broker decimal digits for a symbol.
 * Prefers MT5 `chart.digits` when present; otherwise uses broker-safe defaults.
 */
export function getSymbolDigits(
  symbol?: string | null,
  brokerDigits?: number | null
): number {
  if (
    typeof brokerDigits === "number" &&
    Number.isInteger(brokerDigits) &&
    brokerDigits >= 0 &&
    brokerDigits <= 8
  ) {
    return brokerDigits;
  }
  const upper = (symbol ?? "").toUpperCase();
  if (upper.includes("XAU") || upper.includes("GOLD") || upper.includes("JPY")) {
    return 3;
  }
  if (upper.includes("BTC") || upper.includes("ETH")) {
    return 2;
  }
  return 5;
}

export function formatSymbolPrice(
  value: number,
  symbol?: string | null,
  brokerDigits?: number | null
): string {
  return formatUsNumber(value, getSymbolDigits(symbol, brokerDigits));
}
