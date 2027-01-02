import React from 'react';
import { IconButton, Tooltip } from '@mui/material';
import { KeyboardDoubleArrowDown, KeyboardDoubleArrowLeft, KeyboardDoubleArrowRight, KeyboardDoubleArrowUp } from '@mui/icons-material';

const ARROWS = { left: KeyboardDoubleArrowLeft, right: KeyboardDoubleArrowRight, up: KeyboardDoubleArrowUp, down: KeyboardDoubleArrowDown };
const BACK = { left: 'right', right: 'left', up: 'down', down: 'up' } as const;

/** Folds a panel away, or brings it back. The same for all of them: the arrow tells where the panel goes. */
const PanelToggle: React.FC<{
  label: string;
  open: boolean;
  /** Where it goes when it is folded away. */
  side: keyof typeof ARROWS;
  onClick: () => void;
}> = ({ label, open, side, onClick }) => {
  const Arrow = ARROWS[open ? side : BACK[side]];
  return (
    <Tooltip title={label}>
      <IconButton size="small" color="inherit" aria-label={label} aria-expanded={open} onClick={onClick} sx={{ p: 0.5 }}>
        <Arrow sx={{ fontSize: 18 }} />
      </IconButton>
    </Tooltip>
  );
};

export default PanelToggle;
