import React, { useState } from 'react';
import { Box, Divider, IconButton, ToggleButton, ToggleButtonGroup, Tooltip } from '@mui/material';
import { EditOutlined, LinkOutlined, Refresh, Search, TocOutlined, VerticalSplitOutlined, VisibilityOutlined } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { PANEL_ROW_SX } from '../constants/layout';
import { requestSearch } from '../utils/editorSearch';
import { formatKeyboardShortcut } from '../utils/platform';

type ViewMode = 'split' | 'editor' | 'preview';

const VIEW_MODES = [
  { mode: 'preview', label: 'buttons.previewOnly', Icon: VisibilityOutlined },
  { mode: 'editor', label: 'buttons.editorOnly', Icon: EditOutlined },
  { mode: 'split', label: 'buttons.splitView', Icon: VerticalSplitOutlined },
] as const;

/** Reads the file again. Turns once, so that it can be seen to have worked when the file is the same. */
export const RefreshButton: React.FC<{ disabled: boolean; onClick?: () => Promise<void> }> = ({ disabled, onClick }) => {
  const { t } = useTranslation();
  const [turns, setTurns] = useState(0);
  const label = t('folderTree.refresh');
  return (
    <Tooltip title={label}>
      <span>
        <IconButton size="small" color="inherit" aria-label={label} disabled={disabled} onClick={() => { setTurns((count) => count + 1); void onClick?.(); }}>
          <Refresh sx={{ transform: `rotate(${turns * 360}deg)`, transition: 'transform 0.5s', '@media (prefers-reduced-motion: reduce)': { transition: 'none' } }} />
        </IconButton>
      </span>
    </Tooltip>
  );
};

/** How the file is shown, below its tab. */
const FileToolbar: React.FC<{
  viewMode: ViewMode;
  onViewModeChange?: (mode: ViewMode) => void;
  /** There is an editor to search in. */
  searchable: boolean;
  addressOpen: boolean;
  onAddressToggle?: () => void;
  outlineActive: boolean;
  onOutlineToggle?: () => void;
  /** Further buttons, at the end. */
  children?: React.ReactNode;
}> = ({ viewMode, onViewModeChange, searchable, addressOpen, onAddressToggle, outlineActive, onOutlineToggle, children }) => {
  const { t } = useTranslation();
  return (
    <Box role="toolbar" aria-label={t('settings.viewMode.title')} sx={{ ...PANEL_ROW_SX, gap: 0.5, borderBottom: 1, borderColor: 'divider', bgcolor: 'background.paper' }}>
      <ToggleButtonGroup
        value={viewMode}
        exclusive
        size="small"
        onChange={(_, mode: ViewMode | null) => { if (mode) onViewModeChange?.(mode); }}
        sx={{ '& .MuiToggleButton-root': { py: '2px', px: '8px' }, '& .MuiSvgIcon-root': { fontSize: 18 } }}
      >
        {VIEW_MODES.map(({ mode, label, Icon }) => (
          <Tooltip key={mode} title={t(label)}><ToggleButton value={mode} aria-label={t(label)}><Icon /></ToggleButton></Tooltip>
        ))}
      </ToggleButtonGroup>
      <Divider orientation="vertical" flexItem sx={{ mx: 0.5, my: 0.75 }} />
      <Tooltip title={t('address.toggle')}>
        <IconButton size="small" color={addressOpen ? 'primary' : 'default'} aria-label={t('address.toggle')} aria-pressed={addressOpen} onClick={onAddressToggle}><LinkOutlined /></IconButton>
      </Tooltip>
      <Tooltip title={`${t('search.open')} (${formatKeyboardShortcut('F')})`}>
        <span>
          <IconButton size="small" aria-label={t('search.open')} disabled={!searchable} onClick={requestSearch}><Search /></IconButton>
        </span>
      </Tooltip>
      <Tooltip title={t('outline.toggleOutline')}>
        <IconButton size="small" color={outlineActive ? 'primary' : 'default'} aria-label={t('outline.toggleOutline')} aria-pressed={outlineActive} onClick={onOutlineToggle}><TocOutlined /></IconButton>
      </Tooltip>
      {children}
    </Box>
  );
};

export default FileToolbar;
