// Lucide ISC license applies to the icon artwork:
// https://github.com/lucide-icons/lucide — ISC License
// Inline copy, no runtime dependency (DESIGN-SPEC-0.10 §3.4).
export function Square({ size = 16, className = '' }: { size?: number; className?: string }) {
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
      <rect width="18" height="18" x="3" y="3" rx="2" />
    </svg>
  );
}
