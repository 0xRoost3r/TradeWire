interface ConnectionGuideBannerProps {
  mt5Detected: boolean;
  eaAttached: boolean;
  connected: boolean;
}

export function ConnectionGuideBanner({
  mt5Detected,
  eaAttached,
  connected,
}: ConnectionGuideBannerProps) {
  if (mt5Detected && eaAttached && connected) {
    return null;
  }

  if (!mt5Detected) {
    return (
      <section
        role="status"
        className="panel rounded-lg border-l-2 border-l-red-400/80 px-2.5 py-1.5 text-[10.5px] leading-tight"
      >
        <div className="font-semibold text-zinc-100">
          Chưa mở MetaTrader 5
        </div>
        <p className="text-zinc-400 mt-0.5 truncate" title="Mở MT5 và đăng nhập (hỗ trợ cả bản chuẩn và /portable).">
          Mở MT5 và đăng nhập (hỗ trợ chuẩn &amp;{" "}
          <span className="font-mono-num text-zinc-200">/portable</span>).
        </p>
      </section>
    );
  }

  return (
    <section
      role="status"
      className="panel rounded-lg border-l-2 border-l-amber-400/80 px-2.5 py-1.5 text-[10.5px] leading-tight"
    >
      <div className="font-semibold text-zinc-100 truncate">
        Đã thấy MT5 — Cần gắn TradeWire_EA lên chart XAUUSD
      </div>
      <p className="text-zinc-400 mt-0.5 truncate" title="Mở chart XAUUSD, chọn Template -> TradeWire và bật Algo Trading.">
        Mở <span className="font-mono-num text-zinc-200">XAUUSD</span> →{" "}
        <span className="text-zinc-200 font-medium">Template → TradeWire</span>{" "}
        → bật <span className="font-medium text-zinc-200">Algo Trading</span>.
      </p>
    </section>
  );
}
