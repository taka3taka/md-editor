import React from 'react';
import { Box } from '@mui/material';
import { HEADER_HEIGHT_PX } from '../constants/layout';
import { useOverlayTitleBar } from '../hooks/useOverlayTitleBar';

/** Keeps what covers the header clear of the window buttons of macOS, and lets the window be moved there. */
const TitleBarSpace: React.FC = () =>
  useOverlayTitleBar() ? <Box data-testid="title-bar-space" data-tauri-drag-region sx={{ height: HEADER_HEIGHT_PX, flexShrink: 0 }} /> : null;

export default TitleBarSpace;
