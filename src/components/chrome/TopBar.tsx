import type { OperatingMode } from "../../types/strategy";

interface TopBarProps {
  connected: boolean;
  mt5Detected?: boolean;
  eaAttached?: boolean;
  login: string;
  mode: OperatingMode;
  pinned: boolean;
  journalCount: number;
  onModeChange: (mode: OperatingMode) => void;
  onTogglePin: () => void;
  onOpenJournal: () => void;
  onOpenHelp: () => void;
  onOpenSettings?: () => void;
}

const iconBtn =
  "p-1 rounded transition cursor-pointer text-neutral-400 hover:text-neutral-200 hover:bg-[#1A1F29]";

export function TopBar({
  connected,
  mt5Detected = false,
  eaAttached = false,
  login,
  mode,
  pinned,
  journalCount,
  onModeChange,
  onTogglePin,
  onOpenJournal,
  onOpenHelp,
  onOpenSettings,
}: TopBarProps) {
  const modeColor = "text-zinc-200 border-white/10";

  const isFullyConnected = mt5Detected && eaAttached && connected;
  const isWaitingEa = mt5Detected && !isFullyConnected;

  const dotClass = isFullyConnected
    ? "bg-emerald-500"
    : isWaitingEa
      ? "bg-amber-400"
      : "bg-red-500";

  const statusLabel = isFullyConnected
    ? "MT5 Connected"
    : isWaitingEa
      ? "Chờ EA"
      : "MT5 Offline";

  const statusTextColor = isFullyConnected
    ? "text-zinc-100"
    : isWaitingEa
      ? "text-amber-300"
      : "text-zinc-300";

  return (
    <header
      id="tour-topbar"
      className="px-3 py-1.5 border-b border-white/8 flex items-center justify-between gap-2 bg-[#18191E] shrink-0"
    >
      <div className="flex items-center gap-2 min-w-0">
        <span className="relative flex h-2 w-2 shrink-0" aria-hidden="true">
          {isFullyConnected && (
            <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-60" />
          )}
          <span className={`relative inline-flex rounded-full h-2 w-2 ${dotClass}`} />
        </span>
        <span className={`text-[11px] font-semibold tracking-tight whitespace-nowrap ${statusTextColor}`}>
          {statusLabel}
        </span>
        <span className="text-[11px] font-mono-num text-neutral-400 truncate">
          {login || "—"}
        </span>
      </div>

      <div className="flex items-center gap-1 shrink-0">
        <select
          aria-label="Operating mode"
          value={mode}
          onChange={(e) => onModeChange(e.target.value as OperatingMode)}
          className={`text-[11px] font-semibold font-mono-num bg-[#23252C] border rounded px-2 py-0.5 outline-none cursor-pointer mr-0.5 ${modeColor}`}
        >
          <option value="AUTO_PILOT">AUTO_PILOT</option>
          <option value="HITL">HITL</option>
          <option value="MANUAL">MANUAL</option>
        </select>

        <span id="tour-journal" className="flex items-center gap-0.5 rounded">
          <button
            type="button"
            onClick={onOpenJournal}
            title="Journal: nhật ký thay đổi"
            aria-label="Mở Journal"
            className={`${iconBtn} relative`}
          >
            <svg className="w-3.5 h-3.5" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20" />
            </svg>
            {journalCount > 0 && (
              <span className="absolute -top-0.5 -right-0.5 w-1.5 h-1.5 rounded-full bg-emerald-400" />
            )}
          </button>

          <button
            type="button"
            onClick={onOpenHelp}
            title="Hướng dẫn cho người mới"
            aria-label="Mở hướng dẫn"
            className={iconBtn}
          >
            <svg className="w-3.5 h-3.5" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <circle cx="12" cy="12" r="10" />
              <path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3" />
              <path d="M12 17h.01" />
            </svg>
          </button>

          <button
            type="button"
            onClick={() => onOpenSettings?.()}
            title="Cài đặt & liên kết MT5 / API Key"
            aria-label="Mở cài đặt"
            className={iconBtn}
          >
            <svg className="w-3.5 h-3.5" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
            </svg>
          </button>
        </span>

        {/* Pushpin: tilted outline = free; upright filled = pinned on top */}
        <button
          type="button"
          onClick={onTogglePin}
          aria-pressed={pinned}
          aria-label={pinned ? "Bỏ ghim cửa sổ" : "Ghim cửa sổ luôn nổi"}
          title={pinned ? "Đang ghim luôn nổi. Bấm để bỏ ghim" : "Ghim luôn nổi trên các cửa sổ khác"}
          className={`p-1 rounded transition cursor-pointer ${
            pinned
              ? "bg-white/14 text-white"
              : "text-zinc-400 hover:text-zinc-200 hover:bg-white/8"
          }`}
        >
          <svg
            className={`w-3.5 h-3.5 transition-transform duration-150 ${pinned ? "" : "rotate-45"}`}
            aria-hidden="true"
            viewBox="0 0 24 24"
            fill={pinned ? "currentColor" : "none"}
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <path d="M12 17v5" />
            <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
          </svg>
        </button>
      </div>
    </header>
  );
}
