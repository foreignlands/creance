// Lucide ISC license applies to the icon artwork:
// https://github.com/lucide-icons/lucide — ISC License
// Inline copy, no runtime dependency (DESIGN-SPEC-0.10 §3.4).
export function Info({ size = 16, className = '' }: { size?: number; className?: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      aria-hidden="true"
    >
      <circle cx="12" cy="12" r="10" /> <path d="M12 16v-4" /> <path d="M12 8h.01" />
    </svg>
  );
}
