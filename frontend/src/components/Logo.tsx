import { useId } from 'react';

export function NovaLogo({ size = 36, className = '' }: { size?: number; className?: string }) {
  const id = useId().replace(/[:]/g, '');
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 64 64"
      className={className}
      role="img"
      aria-label="NOVA"
    >
      <defs>
        <linearGradient id={`grad-${id}`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="rgb(var(--c-primary))" />
          <stop offset="1" stopColor="rgb(var(--c-secondary))" />
        </linearGradient>
      </defs>
      <rect x="2" y="2" width="60" height="60" rx="16" fill="rgb(var(--c-surface))" />
      <rect
        x="2.5"
        y="2.5"
        width="59"
        height="59"
        rx="15.5"
        fill="none"
        stroke={`url(#grad-${id})`}
        strokeWidth="2.5"
      />
      <path
        d="M19 45V19l26 26V19"
        fill="none"
        stroke={`url(#grad-${id})`}
        strokeWidth="5.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="45" cy="19" r="3.2" fill="rgb(var(--c-text))" />
    </svg>
  );
}

export function NovaLogoMark({ className = '' }: { className?: string }) {
  return (
    <div className={`flex items-center gap-2.5 ${className}`}>
      <NovaLogo size={34} />
      <div className="leading-none">
        <span className="text-lg font-extrabold tracking-[0.18em] text-text">NOVA</span>
        <span className="block text-[10px] font-medium uppercase tracking-[0.22em] text-muted">
          Server Manager
        </span>
      </div>
    </div>
  );
}
