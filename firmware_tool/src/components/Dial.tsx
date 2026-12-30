import React from 'react';
import { cn } from '../utils/cn';

// The gauge of the remote's stats page (firmware/slint/ui/round-stats.slint)
const START = 140;
const SPAN = 260;
const RADIUS = 88;

const point = (angle: number) => {
  const radians = (angle * Math.PI) / 180;
  return `${100 + RADIUS * Math.cos(radians)} ${100 + RADIUS * Math.sin(radians)}`;
};
const ARC = `M ${point(START)} A ${RADIUS} ${RADIUS} 0 1 1 ${point(START + SPAN)}`;

interface DialProps {
  /** The large text. Keep it short. */
  value: string;
  label?: string;
  /** 0 to 100, or `busy` while the length is not known. */
  progress?: number | 'busy';
  color?: string;
}

/** The round screen of the remote. The text next to it says the same, so screen readers skip it. */
export const Dial: React.FC<DialProps> = ({ value, label, progress = 0, color = '#2196f3' }) => {
  const busy = progress === 'busy';
  return (
    <svg viewBox="0 0 200 200" aria-hidden className="w-full font-display font-semibold">
      <circle cx="100" cy="100" r="99" fill="#000" stroke="#414141" strokeWidth="2" />
      <g fill="none" strokeWidth="10" strokeLinecap="round">
        <path d={ARC} stroke="#2c2c2c" />
        {(busy || progress > 0) && (
          <path
            d={ARC}
            stroke={color}
            pathLength={100}
            strokeDasharray={busy ? '16 100' : `${progress} 100`}
            className={cn(busy ? 'dial-busy' : 'transition-all duration-300')}
          />
        )}
      </g>
      <text
        x="100"
        y="100"
        fill="#fff"
        fontSize={value.length > 6 ? 26 : 36}
        textAnchor="middle"
        dominantBaseline="central"
      >
        {value}
      </text>
      {label && (
        <text x="100" y="138" fill="#9a9a9a" fontSize="15" textAnchor="middle">
          {label}
        </text>
      )}
    </svg>
  );
};
