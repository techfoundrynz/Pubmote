import React from 'react';
import { cn } from '../utils/cn';

// Echoes the round AMOLED arc gauge in firmware/slint/ui/round-stats.slint
const START = 140;
const SPAN = 260;
const RADIUS = 38;

const point = (angle: number) => {
  const radians = (angle * Math.PI) / 180;
  return `${50 + RADIUS * Math.cos(radians)} ${50 + RADIUS * Math.sin(radians)}`;
};
const ARC = `M ${point(START)} A ${RADIUS} ${RADIUS} 0 1 1 ${point(START + SPAN)}`;

export interface DialProps {
  /** Short center readout (e.g., "55%", "OK", "!", "—"). */
  value: string;
  /** 0 to 100, or 'busy' for an indeterminate sweep. */
  progress?: number | 'busy';
  /** Stroke color for the active arc. */
  color?: string;
}

/** Miniature round AMOLED status gauge echoing the physical Pubmote display. */
export const Dial: React.FC<DialProps> = ({ value, progress = 0, color = '#3898ff' }) => {
  const busy = progress === 'busy';
  const id = React.useId();

  return (
    <svg
      viewBox="0 0 100 100"
      aria-hidden
      className="h-12 w-12 flex-shrink-0 font-display font-semibold drop-shadow-sm"
    >
      <defs>
        <linearGradient id={`${id}-bezel`} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor="#4b5563" />
          <stop offset="50%" stopColor="#27303d" />
          <stop offset="100%" stopColor="#161b23" />
        </linearGradient>
        <radialGradient id={`${id}-glass`} cx="35%" cy="28%" r="72%">
          <stop offset="0%" stopColor="#1b222d" />
          <stop offset="100%" stopColor="#090c11" />
        </radialGradient>
      </defs>
      {/* Brushed metallic bezel + subtly lit AMOLED glass */}
      <circle cx="50" cy="50" r="49" fill={`url(#${id}-bezel)`} />
      <circle
        cx="50"
        cy="50"
        r="45.5"
        fill={`url(#${id}-glass)`}
        stroke="#0f141b"
        strokeWidth="1"
      />
      <g fill="none" strokeWidth="6" strokeLinecap="round">
        <path d={ARC} stroke="#283240" />
        {(busy || progress > 0) && (
          <path
            d={ARC}
            stroke={color}
            pathLength={100}
            strokeDasharray={busy ? '22 100' : `${progress} 100`}
            className={cn(busy ? 'dial-busy' : 'transition-all duration-300')}
          />
        )}
      </g>
      <text
        x="50"
        y="51"
        fill="#f1f5f9"
        fontSize={value.length > 5 ? 14.5 : value.length > 3 ? 18 : 22}
        textAnchor="middle"
        dominantBaseline="central"
      >
        {value}
      </text>
    </svg>
  );
};
