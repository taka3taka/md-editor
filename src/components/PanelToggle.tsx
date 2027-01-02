import React from 'react';
import { SvgIcon } from '@mui/material';
import TipButton from './TipButton';

/** Inside of the frame, which is 3 to 21 wide and 5 to 19 high. */
const PARTS = {
  edge: { left: 'M5 7h4v10H5z', right: 'M15 7h4v10h-4z', up: 'M5 7h14v3H5z', down: 'M5 14h14v3H5z' },
  half: { left: 'M5 7h7v10H5z', right: 'M12 7h7v10h-7z', up: 'M5 7h14v5H5z', down: 'M5 12h14v5H5z' },
};

/** Hides a panel, or brings it back. The same for all of them: the part where the panel is, filled while it is shown. */
const PanelToggle: React.FC<{
  label: string;
  open: boolean;
  /** Where the panel is. */
  side: 'left' | 'right' | 'up' | 'down';
  /** For the panels with the contents. The others are at the edge of the window. */
  half?: boolean;
  onClick: () => void;
}> = ({ label, open, side, half = false, onClick }) => (
  <TipButton label={label} color="inherit" aria-expanded={open} data-side={side} onClick={onClick} sx={{ p: 0.5 }}>
    <SvgIcon sx={{ fontSize: 18 }}>
      <rect x="3" y="5" width="18" height="14" rx="3" fill="none" stroke="currentColor" strokeWidth="1.6" />
      <path d={PARTS[half ? 'half' : 'edge'][side]} fill={open ? 'currentColor' : 'none'} stroke="currentColor" strokeWidth={open ? 0 : 1} opacity={open ? 1 : 0.6} />
    </SvgIcon>
  </TipButton>
);

export default PanelToggle;
