export function TradeWireLogo({ className = "w-4 h-4" }: { className?: string }) {
  return (
    <svg
      className={className}
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
    >
      <rect
        x="1"
        y="1"
        width="22"
        height="22"
        rx="5"
        fill="#1D1E24"
        stroke="rgba(255,255,255,0.16)"
        strokeWidth="1.2"
      />
      {/* Crisp monochrome wire-pulse monogram */}
      <path
        d="M5 8.5H10.5M7.75 8.5V16M10.5 16L13 9.5L15.25 15L17.5 10.5L19 10.5"
        stroke="#F4F4F5"
        strokeWidth="1.75"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="19" cy="10.5" r="1.4" fill="#34D399" />
    </svg>
  );
}
