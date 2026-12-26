import React from 'react';
import { Box } from '@mui/material';

/** A turning ring that fades out towards its end. */
const Spinner: React.FC<{ size?: number; color?: string; label: string }> = ({ size = 14, color = 'currentColor', label }) => (
  <Box
    component="span"
    role="img"
    aria-label={label}
    title={label}
    sx={{
      display: 'inline-block',
      flexShrink: 0,
      width: size,
      height: size,
      borderRadius: '50%',
      background: `conic-gradient(transparent 60deg, ${color} 210deg)`,
      mask: 'radial-gradient(farthest-side, transparent calc(100% - 2.5px), #000 calc(100% - 2px))',
      '@keyframes terminal-spin': { to: { transform: 'rotate(1turn)' } },
      animation: 'terminal-spin 0.9s linear infinite',
      '@media (prefers-reduced-motion: reduce)': { animationDuration: '4s' },
    }}
  />
);

export default Spinner;
