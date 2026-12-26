import React, { useState, useEffect } from 'react';
import { AppBar, Box, Toolbar, IconButton, Menu, MenuItem, ToggleButton, ToggleButtonGroup } from '@mui/material';
import { FolderOpen, Save, SaveAlt, Add, Settings as SettingsIcon2, HelpOutline, Schedule, AccountTree, VerticalSplitOutlined, EditOutlined, VisibilityOutlined, FolderOutlined, TocOutlined, MoreHoriz } from '@mui/icons-material';

import { RecentFile } from '../types/recentFiles';
import { storeApi } from '../api/storeApi';
import { Tab } from '../types/tab';
import { FolderTreeDisplayMode } from '../types/folderTree';
import { formatKeyboardShortcut } from '../utils/platform';
import { TerminalOutlined } from '@mui/icons-material';
import AgentMenuButton from './AgentMenu';
import { useOverlayTitleBar } from '../hooks/useOverlayTitleBar';
import { HEADER_HEIGHT_PX } from '../constants/layout';
import { terminalStore, useTerminalState } from '../utils/terminalStore';
import { Tooltip } from '@mui/material';

/** Room for the window buttons of macOS. */
const WINDOW_BUTTONS_PX = 82;

interface AppHeaderProps {
  // State
  viewMode: 'split' | 'editor' | 'preview';
  fileMenuAnchor: HTMLElement | null;
  activeTab: Tab | null;
  // Whether the outline is currently showing (drives the button's lit/dimmed state).
  outlineActive: boolean;
  folderTreePanelOpen: boolean;
  folderTreeDisplayMode: FolderTreeDisplayMode;
  rinActive: boolean;
  /** Receives the place for the tabs. */
  tabSlotRef?: React.Ref<HTMLElement>;
  /** Width of the folder panel below, so that the tabs start where the editor does. */
  leftWidth?: number;

  // Handlers
  onViewModeChange: (newViewMode: 'split' | 'editor' | 'preview') => void;
  onRinToggle: () => void;
  onFileMenuOpen: (event: React.MouseEvent<HTMLElement>) => void;
  onFileMenuClose: () => void;
  onNewTab: () => void;
  onOpenFile: () => void;
  onOpenFolder: () => void;
  onSaveFile: () => void;
  onSaveFileAs: () => void;
  onSaveWithVariables: () => void;
  onSettingsOpen: () => void;
  onHelpOpen: () => void;
  onRecentFileSelect: (filePath: string) => void;
  onOutlineToggle: () => void;
  onFolderTreeToggle: () => void;

  // Translation
  t: (key: string, options?: Record<string, string | number>) => string;
}

const AppHeader: React.FC<AppHeaderProps> = ({
  viewMode,
  fileMenuAnchor,
  activeTab,
  outlineActive,
  folderTreePanelOpen,
  folderTreeDisplayMode,
  tabSlotRef,
  leftWidth = 0,
  onViewModeChange,
  onFileMenuOpen,
  onFileMenuClose,
  onNewTab,
  onOpenFile,
  onOpenFolder,
  onSaveFile,
  onSaveFileAs,
  onSaveWithVariables,
  onSettingsOpen,
  onHelpOpen,
  onRecentFileSelect,
  onOutlineToggle,
  onFolderTreeToggle,
  t,
}) => {
  const [recentFiles, setRecentFiles] = useState<RecentFile[]>([]);
  const { visible: terminalVisible } = useTerminalState();
  const overlayTitleBar = useOverlayTitleBar();
  const startPadding = overlayTitleBar ? WINDOW_BUTTONS_PX : leftWidth ? 0 : 12;

  // Load recent files
  useEffect(() => {
    const loadRecentFiles = async () => {
      try {
        const files = await storeApi.loadRecentFiles();
        setRecentFiles(files.slice(0, 10)); // Show max 10 items in menu
      } catch (error) {
        console.error('Failed to load recent files:', error);
      }
    };

    if (fileMenuAnchor) {
      loadRecentFiles();
    }
  }, [fileMenuAnchor]);

  const handleRecentFileSelect = (filePath: string) => {
    onRecentFileSelect(filePath);
    onFileMenuClose();
  };
  return (
    <AppBar position="static">
      {/* ヘッダーとボタンを小さくする。macOSではタイトルバーを兼ねるので、ボタンとタブ以外の所でウインドウを動かせる */}
      <Toolbar
        data-tauri-drag-region="deep"
        disableGutters
        variant="dense"
        sx={{
          '&&': { minHeight: HEADER_HEIGHT_PX },
          pr: 1.5,
          pl: `${startPadding}px`,
          '& .MuiSvgIcon-root': { fontSize: 18 },
          '& .MuiIconButton-root': { p: 0.5 },
          '& .MuiToggleButton-root': { py: '2px', px: '6px' },
        }}
      >
        {/* The title that the window no longer shows */}
        <Box sx={{ flexShrink: 0, boxSizing: 'border-box', minWidth: `${Math.max(0, leftWidth - startPadding)}px`, pr: overlayTitleBar ? 1.5 : 0, whiteSpace: 'nowrap', cursor: 'default', userSelect: 'none', typography: 'body2', fontSize: '0.8125rem', fontWeight: 600 }}>
          {overlayTitleBar && t('app.title')}
        </Box>
        <Box ref={tabSlotRef} sx={{ flex: 1, minWidth: 0, mr: 1 }} />

        <ToggleButtonGroup
          value={viewMode}
          exclusive
          onChange={(_, newViewMode) => {
            if (newViewMode !== null) {
              onViewModeChange(newViewMode);
            }
          }}
          size="small"
          sx={{
            mr: 1,
            '& .MuiToggleButton-root': {
              color: 'inherit',
              opacity: 0.5,
              '&.Mui-selected': {
                opacity: 1,
                color: 'inherit',
              },
            },
          }}
        >
          <ToggleButton value="split" aria-label={t('buttons.splitView')}>
            <VerticalSplitOutlined />
          </ToggleButton>
          <ToggleButton value="editor" aria-label={t('buttons.editorOnly')}>
            <EditOutlined />
          </ToggleButton>
          <ToggleButton value="preview" aria-label={t('buttons.previewOnly')}>
            <VisibilityOutlined />
          </ToggleButton>
        </ToggleButtonGroup>

        <Tooltip title={folderTreeDisplayMode === 'off' ? t('folderTree.openFolder') : t('folderTree.toggleExplorer')}>
          <IconButton
            color="inherit"
            onClick={folderTreeDisplayMode === 'off' ? onOpenFolder : onFolderTreeToggle}
            sx={{
              mr: 0.5,
              opacity: folderTreeDisplayMode === 'off' ? 0.5 : folderTreePanelOpen ? 1 : 0.5,
            }}
          >
            <FolderOutlined />
          </IconButton>
        </Tooltip>

        <Tooltip title={t('terminal.toggle')}>
          <IconButton
            color="inherit"
            aria-label={t('terminal.toggle')}
            onClick={() => terminalStore.toggle()}
            sx={{ mr: 0.5, opacity: terminalVisible ? 1 : 0.5 }}
          >
            <TerminalOutlined />
          </IconButton>
        </Tooltip>

        <Box sx={{ mr: 0.5 }}><AgentMenuButton /></Box>

        <Tooltip title={t('outline.toggleOutline')}>
          <IconButton
            color="inherit"
            onClick={onOutlineToggle}
            sx={{
              mr: 0.5,
              opacity: outlineActive ? 1 : 0.5,
            }}
          >
            <TocOutlined />
          </IconButton>
        </Tooltip>

        <IconButton
          color="inherit"
          onClick={onFileMenuOpen}
        >
          <MoreHoriz />
        </IconButton>
      </Toolbar>

      {/* File Menu */}
      <Menu
        anchorEl={fileMenuAnchor}
        open={Boolean(fileMenuAnchor)}
        onClose={onFileMenuClose}
      >
        <MenuItem onClick={() => { onNewTab(); onFileMenuClose(); }}>
          <Add sx={{ mr: 1 }} />
          <span>{t('buttons.newFile')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('N')}
          </span>
        </MenuItem>

        <MenuItem onClick={() => { onOpenFile(); onFileMenuClose(); }}>
          <FolderOpen sx={{ mr: 1 }} />
          <span>{t('buttons.openFile')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('O')}
          </span>
        </MenuItem>

        <MenuItem onClick={() => { onOpenFolder(); onFileMenuClose(); }}>
          <AccountTree sx={{ mr: 1 }} />
          <span>{t('folderTree.openFolder')}</span>
        </MenuItem>

        {/* Recent files submenu */}
        {recentFiles.length > 0 && (
          <MenuItem disabled>
            <Schedule sx={{ mr: 1 }} />
            <span>{t('recentFiles.title')}</span>
          </MenuItem>
        )}
        {recentFiles.map((file) => (
          <MenuItem
            key={file.id}
            onClick={() => handleRecentFileSelect(file.filePath)}
            style={{ paddingLeft: 36 }}
          >
            <span style={{ lineHeight: 1.2 }}>
              {file.fileName}
            </span>
          </MenuItem>
        ))}

        <MenuItem
          onClick={() => { onSaveFile(); onFileMenuClose(); }}
          disabled={!activeTab}
        >
          <Save sx={{ mr: 1 }} />
          <span>{t('buttons.save')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('S')}
          </span>
        </MenuItem>

        <MenuItem
          onClick={() => { onSaveFileAs(); onFileMenuClose(); }}
          disabled={!activeTab}
        >
          <SaveAlt sx={{ mr: 1 }} />
          <span>{t('buttons.saveAs')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('S', true)}
          </span>
        </MenuItem>

        <MenuItem
          onClick={() => { onSaveWithVariables(); onFileMenuClose(); }}
          disabled={!activeTab}
        >
          <SaveAlt sx={{ mr: 1 }} />
          <span>{t('buttons.saveWithVariables')}</span>
        </MenuItem>

        <MenuItem onClick={() => { onSettingsOpen(); onFileMenuClose(); }}>
          <SettingsIcon2 sx={{ mr: 1 }} />
          {t('buttons.settings')}
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut(',')}
          </span>
        </MenuItem>

        <MenuItem onClick={() => { onHelpOpen(); onFileMenuClose(); }}>
          <HelpOutline sx={{ mr: 1 }} />
          {t('help.title')}
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            F1
          </span>
        </MenuItem>
      </Menu>
    </AppBar>
  );
};

export default AppHeader;