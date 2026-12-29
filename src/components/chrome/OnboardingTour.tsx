import { useEffect, useState } from "react";

interface TourStep {
  target: string | null;
  title: string;
  body: string;
}

export const TOUR_STEPS: TourStep[] = [
  {
    target: null,
    title: "Chào mừng đến TradeWire",
    body: "TradeWire là bảng điều khiển đi kèm MT5. App không vẽ chart: AI tính vùng mua/bán, còn MT5 vẽ vùng đó lên chart của bạn. Hướng dẫn nhanh này mất khoảng 1 phút.",
  },
  {
    target: "tour-topbar",
    title: "Trạng thái MT5 & chế độ",
    body: "Chấm xanh = đã kết nối MT5. AUTO_PILOT: AI tự cập nhật. HITL: AI đề xuất, bạn duyệt. MANUAL: AI tạm dừng, bạn tự điều khiển. Biểu tượng ghim giữ app luôn nổi trên cửa sổ khác.",
  },
  {
    target: "tour-news",
    title: "Tin USD HIGH & Pre-News Guard",
    body: "Hiển thị tin mạnh gần nhất và đếm ngược theo giờ UTC+7. Từ T-15 phút, hệ thống tự ép khoảng cách lưới (distance) ≥ 120 để tránh bị quét khi tin ra.",
  },
  {
    target: "tour-metrics",
    title: "Chỉ số sống còn",
    body: "Equity (đã khóa riêng \$4k cho BTC), lãi/lỗ đang thả nổi (Floating) và tiến độ mục tiêu ngày (Daily Goal, đơn vị cent).",
  },
  {
    target: "tour-ladder",
    title: "Bậc thang khối lượng",
    body: "5 mức tổng lot cho phép: 0.02 | 0.09 | 0.30 | 0.51 | 0.68. Ô vàng là mức hiện tại. Chạm 0.51 hệ thống tự khóa lưới (HOLD_GRID).",
  },
  {
    target: "tour-ai",
    title: "AI Brain Router",
    body: "Gemini là bộ não chính; Conservative Fallback là phương án an toàn khi AI lỗi hoặc quá tải. Phần chữ bên dưới là phân tích tiếng Việt của lần tính gần nhất.",
  },
  {
    target: "tour-overlay",
    title: "Thông số đang vẽ trên MT5",
    body: "buy_zone / sell_zone là vùng chữ nhật xuất hiện trên chart MT5. distance là bước lưới, takeprofit tính bằng pips, stoploss tính bằng cent. Khung nháy xanh = vừa đồng bộ xuống MT5.",
  },
  {
    target: "tour-keyframes",
    title: "Keyframes",
    body: "Các mốc giá đang chờ. Khi giá chạm một mốc, AI tự vẽ lại bộ keyframes mới (mốc HOLD sẽ khóa lưới ngay).",
  },
  {
    target: "tour-actions",
    title: "3 nút hành động",
    body: "Compose: yêu cầu AI tính lại chiến lược. Manual: chuyển sang MANUAL. HOLD_GRID: khẩn cấp xóa 2 vùng, distance = 2000, TP = 20 để bảo vệ vốn.",
  },
  {
    target: "tour-journal",
    title: "Journal & trợ giúp",
    body: "Journal ghi lại mọi thay đổi (ai làm, lúc nào, lý do). Nút ? mở lại hướng dẫn này bất cứ lúc nào. Chúc bạn giao dịch an toàn!",
  },
];

interface OnboardingTourProps {
  onFinish: () => void;
}

export function OnboardingTour({ onFinish }: OnboardingTourProps) {
  const [index, setIndex] = useState(0);
  const step = TOUR_STEPS[index];
  const isLast = index === TOUR_STEPS.length - 1;
  const [cardOnTop, setCardOnTop] = useState(false);

  useEffect(() => {
    const prev = document.querySelectorAll(".tour-highlight");
    prev.forEach((el) => el.classList.remove("tour-highlight"));

    if (!step.target) {
      setCardOnTop(false);
      return;
    }
    const el = document.getElementById(step.target);
    if (!el) return;
    el.scrollIntoView({ block: "center", behavior: "smooth" });
    el.classList.add("tour-highlight");
    const rect = el.getBoundingClientRect();
    setCardOnTop(rect.top + rect.height / 2 > window.innerHeight / 2);

    return () => el.classList.remove("tour-highlight");
  }, [index, step.target]);

  return (
    <>
      <div className="fixed inset-0 z-40 bg-black/65" aria-hidden="true" />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Hướng dẫn cho người mới"
        className={`fixed left-3 right-3 z-[60] ${cardOnTop ? "top-3" : "bottom-3"}`}
      >
        <div className="bg-[#111419] border border-emerald-500/40 rounded-lg p-3 shadow-2xl">
          <div className="flex items-center justify-between mb-1">
            <span className="text-[10px] font-mono-num text-emerald-400">
              {index + 1} / {TOUR_STEPS.length}
            </span>
            <button
              type="button"
              onClick={onFinish}
              className="text-[10.5px] text-neutral-500 hover:text-neutral-300 cursor-pointer"
            >
              Bỏ qua
            </button>
          </div>
          <div className="text-[12.5px] font-semibold text-neutral-100">
            {step.title}
          </div>
          <p className="text-[11.5px] leading-relaxed text-neutral-300 mt-1">
            {step.body}
          </p>
          <div className="flex items-center justify-between mt-3">
            <button
              type="button"
              disabled={index === 0}
              onClick={() => setIndex((i) => Math.max(0, i - 1))}
              className="text-[11px] px-2.5 py-1 rounded border border-[#252C38] text-neutral-300 disabled:opacity-30 cursor-pointer"
            >
              Quay lại
            </button>
            <button
              type="button"
              onClick={() => (isLast ? onFinish() : setIndex((i) => i + 1))}
              className="text-[11px] font-semibold px-3 py-1 rounded bg-emerald-500/20 border border-emerald-500/50 text-emerald-300 hover:bg-emerald-500/30 cursor-pointer"
            >
              {isLast ? "Hoàn tất" : "Tiếp"}
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
