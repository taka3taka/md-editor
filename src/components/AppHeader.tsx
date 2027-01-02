import React, { useState, useEffect } from 'react';
import { AppBar, Box, Toolbar, Divider, IconButton, Menu, MenuItem } from '@mui/material';
import { Close, FolderOpen, FolderOpenOutlined, MoreHoriz, Save, SaveAlt, Add, Schedule, ViewSidebarOutlined, KeyboardDoubleArrowDown, KeyboardDoubleArrowLeft, KeyboardDoubleArrowRight, KeyboardDoubleArrowUp } from '@mui/icons-material';

import { RecentFile } from '../types/recentFiles';
import { storeApi } from '../api/storeApi';
import { Tab } from '../types/tab';
import { FolderTreeDisplayMode } from '../types/folderTree';
import { formatKeyboardShortcut } from '../utils/platform';
import { TerminalOutlined } from '@mui/icons-material';
import AgentMenuButton from './AgentMenu';
import CreateButton from './CreateButton';
import { useOverlayTitleBar } from '../hooks/useOverlayTitleBar';
import { HEADER_HEIGHT_PX, WINDOW_BUTTONS_PX } from '../constants/layout';
import BotMenuButton from './bots/BotMenu';
import { isOnLeft, reachesHeader, terminalStore, useTerminalState } from '../utils/terminalStore';
import { Tooltip } from '@mui/material';

interface AppHeaderProps {
  // State
  tabs: Tab[];
  activeTab: Tab | null;
  folderTreePanelOpen: boolean;
  folderTreeDisplayMode: FolderTreeDisplayMode;
  rinActive: boolean;
  /** Receives the place for the tabs. */
  tabSlotRef?: React.Ref<HTMLElement>;
  /** Receives the place for the heading of the terminal. */
  terminalSlotRef?: React.Ref<HTMLElement>;
  /** Width of the folder panel below, so that the tabs start where the editor does. */
  leftWidth?: number;

  // Handlers
  onRinToggle: () => void;
  onCloseAllTabs: () => void;
  onCloseSavedTabs: () => void;
  onNewTab: () => void;
  onOpenFile: () => void;
  onOpenFolder: () => void;
  onSaveFile: () => void;
  onSaveFileAs: () => void;
  onSaveWithVariables: () => void;
  onRecentFileSelect: (filePath: string) => void;
  onFolderTreeToggle: () => void;

  // Translation
  t: (key: string, options?: Record<string, string | number>) => string;
}

/** The part of the header above the file view has too little room for the tabs and all buttons. */
const NARROW = '@container (max-width: 520px)';

const AppHeader: React.FC<AppHeaderProps> = ({
  tabs,
  activeTab,
  folderTreePanelOpen,
  folderTreeDisplayMode,
  tabSlotRef,
  terminalSlotRef,
  leftWidth = 0,
  onCloseAllTabs,
  onCloseSavedTabs,
  onNewTab,
  onOpenFile,
  onOpenFolder,
  onSaveFile,
  onSaveFileAs,
  onSaveWithVariables,
  onRecentFileSelect,
  onFolderTreeToggle,
  t,
}) => {
  const [recentFiles, setRecentFiles] = useState<RecentFile[]>([]);
  const [fileMenu, setFileMenu] = useState<HTMLElement | null>(null);
  const closeMenu = () => setFileMenu(null);
  // Pinned tabs stay open, so they do not count as closable
  const closable = tabs.filter((tab) => !tab.isPinned);
  const terminal = useTerminalState();
  const { visible: terminalVisible, position, viewerHidden } = terminal;
  const terminalOnTop = reachesHeader(terminal);
  const terminalOnLeft = isOnLeft(terminal);
  // The file view folds away from the terminal, and comes back the other way
  const [HideArrow, ShowArrow] = terminalOnLeft
    ? [KeyboardDoubleArrowRight, KeyboardDoubleArrowLeft]
    : position === 'right' ? [KeyboardDoubleArrowLeft, KeyboardDoubleArrowRight] : [KeyboardDoubleArrowUp, KeyboardDoubleArrowDown];
  const overlayTitleBar = useOverlayTitleBar();
  const startPadding = overlayTitleBar ? WINDOW_BUTTONS_PX : leftWidth || terminalOnLeft ? 0 : 12;
  // What is above the folder panel starts at the edge of the window only without the terminal
  const folderStart = terminalOnLeft ? 0 : startPadding;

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

    if (fileMenu) {
      loadRecentFiles();
    }
  }, [fileMenu]);

  const handleRecentFileSelect = (filePath: string) => {
    onRecentFileSelect(filePath);
    closeMenu();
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
          pl: `${startPadding}px`,
          '--header-start': `${startPadding}px`,
          '& .MuiSvgIcon-root': { fontSize: 18 },
          '& .MuiIconButton-root': { p: 0.5 },
        }}
      >
        {/* Above the folder panel */}
        <Box data-testid="header-folder" sx={{ order: terminalOnLeft ? 1 : 0, display: 'flex', alignItems: 'center', flexShrink: 0, boxSizing: 'border-box', minWidth: `${Math.max(0, leftWidth - folderStart)}px`, pl: terminalOnLeft ? 1 : 0, pr: 0.5 }}>
          {/* The title that the window no longer shows */}
          <Box sx={{ flex: 1, pr: overlayTitleBar ? 1 : 0, whiteSpace: 'nowrap', cursor: 'default', userSelect: 'none', typography: 'body2', fontSize: '0.8125rem', fontWeight: 600 }}>
            {overlayTitleBar && t('app.title')}
          </Box>
          {folderTreeDisplayMode !== 'off' && (
            <Tooltip title={t('folderTree.toggleExplorer')}>
              <IconButton color="inherit" aria-label={t('folderTree.toggleExplorer')} onClick={onFolderTreeToggle} sx={{ mr: 0.5, opacity: folderTreePanelOpen ? 1 : 0.5 }}>
                {/* Drawn with the panel on the right */}
                <ViewSidebarOutlined sx={{ transform: terminalOnLeft ? 'none' : 'scaleX(-1)' }} />
              </IconButton>
            </Tooltip>
          )}
          <Tooltip title={t('folderTree.openFolder')}>
            <IconButton color="inherit" aria-label={t('folderTree.openFolder')} onClick={onOpenFolder}>
              <FolderOpenOutlined />
            </IconButton>
          </Tooltip>
        </Box>

        {/* Above the file view, and hidden with it. The heading of the terminal has the button to bring it back. */}
        <Box
          data-testid="header-file-view"
          sx={{
            display: viewerHidden ? 'none' : 'flex', alignItems: 'center', minWidth: 0, flex: 1, containerType: 'inline-size',
            // The arrows would leave no room for a tab; they still scroll sideways
            [NARROW]: { '& .MuiTabs-scrollButtons': { display: 'none' } },
          }}
        >
          <Box ref={tabSlotRef} sx={{ flex: 1, minWidth: 0, mr: 0.5 }} />
          <Tooltip title={t('tabs.moreActions')}>
            <IconButton color="inherit" aria-label={t('tabs.moreActions')} aria-haspopup="menu" onClick={(e) => setFileMenu(e.currentTarget)} sx={{ mr: 0.5 }}>
              <MoreHoriz />
            </IconButton>
          </Tooltip>
          {terminalVisible && (
            <Tooltip title={t('terminal.hideViewer')}>
              <IconButton color="inherit" aria-label={t('terminal.hideViewer')} onClick={() => terminalStore.setViewerHidden(true)} sx={{ mr: 0.5 }}>
                {/* Folds away from the terminal */}
                <HideArrow />
              </IconButton>
            </Tooltip>
          )}
        </Box>

        {/* In the place of the file view that was folded away */}
        {viewerHidden && (
          <Tooltip title={t('terminal.showViewer')}>
            <IconButton color="inherit" aria-label={t('terminal.showViewer')} onClick={() => terminalStore.setViewerHidden(false)} sx={{ mx: 0.5 }}>
              <ShowArrow />
            </IconButton>
          </Tooltip>
        )}

        {/* Above the terminal, whose panel puts its heading here when it reaches up to the header. */}
        <Box ref={terminalSlotRef} sx={{ order: terminalOnLeft ? -1 : 0, display: 'flex', alignSelf: 'stretch', minWidth: 0, flex: viewerHidden ? 1 : '0 0 auto' }} />
        {!terminalOnTop && (
          <Box sx={{ display: 'flex', alignItems: 'center', flexShrink: 0, pr: 1 }}>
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
            {/* The panel has these buttons too */}
            {!terminalVisible && <><CreateButton /><BotMenuButton /><AgentMenuButton /></>}
          </Box>
        )}
      </Toolbar>

      {/* What can be done with the files */}
      <Menu
        anchorEl={fileMenu}
        open={Boolean(fileMenu)}
        onClose={closeMenu}
      >
        <MenuItem onClick={() => { onNewTab(); closeMenu(); }}>
          <Add sx={{ mr: 1 }} />
          <span>{t('buttons.newFile')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('N')}
          </span>
        </MenuItem>

        <MenuItem onClick={() => { onOpenFile(); closeMenu(); }}>
          <FolderOpen sx={{ mr: 1 }} />
          <span>{t('buttons.openFile')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('O')}
          </span>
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
          onClick={() => { onSaveFile(); closeMenu(); }}
          disabled={!activeTab}
        >
          <Save sx={{ mr: 1 }} />
          <span>{t('buttons.save')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('S')}
          </span>
        </MenuItem>

        <MenuItem
          onClick={() => { onSaveFileAs(); closeMenu(); }}
          disabled={!activeTab}
        >
          <SaveAlt sx={{ mr: 1 }} />
          <span>{t('buttons.saveAs')}</span>
          <span style={{ marginLeft: 'auto', paddingLeft: 16, fontSize: '0.6875rem', opacity: 0.7 }}>
            {formatKeyboardShortcut('S', true)}
          </span>
        </MenuItem>

        <MenuItem
          onClick={() => { onSaveWithVariables(); closeMenu(); }}
          disabled={!activeTab}
        >
          <SaveAlt sx={{ mr: 1 }} />
          <span>{t('buttons.saveWithVariables')}</span>
        </MenuItem>

        <Divider />
        <MenuItem disabled={closable.length === 0} onClick={() => { onCloseAllTabs(); closeMenu(); }}>
          <Close sx={{ mr: 1 }} />
          <span>{t('tabs.closeAll')}</span>
        </MenuItem>

        <MenuItem disabled={closable.every((tab) => tab.isModified)} onClick={() => { onCloseSavedTabs(); closeMenu(); }}>
          <Close sx={{ mr: 1 }} />
          <span>{t('tabs.closeSaved')}</span>
        </MenuItem>
      </Menu>
    </AppBar>
  );
};

export default AppHeader;