/** The Phoenix Connect mark: a rising flame with wings, drawn in the theme's accent color. */
export function Logo({ size = 28, className = "" }: { size?: number; className?: string }) {
  return (
    <svg className={`logo ${className}`} width={size} height={size} viewBox="0 0 32 32" fill="none" aria-hidden="true">
      <path
        d="M16 3c1.2 3.6 4.6 5.6 4.6 10 0 1.5-.4 2.7-1 3.7 1.7-.6 3.1-1.9 3.8-3.6 1.6 1.9 2.6 4.3 2.6 6.9C26 25.6 21.5 29 16 29S6 25.6 6 20c0-2.6 1-5 2.6-6.9.7 1.7 2.1 3 3.8 3.6-.6-1-1-2.2-1-3.7C11.4 8.6 14.8 6.6 16 3Z"
        fill="currentColor"
      />
      <path d="M16 15c.7 2 2.6 3 2.6 5.6A2.6 2.6 0 0 1 16 23.2a2.6 2.6 0 0 1-2.6-2.6C13.4 18 15.3 17 16 15Z" fill="var(--bg-0, #111)" opacity=".55" />
    </svg>
  );
}
