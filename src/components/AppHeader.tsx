import React, { useState, useEffect } from 'react';
import { AppBar, Box, Toolbar, Divider, IconButton, Menu, MenuItem, ToggleButton, ToggleButtonGroup } from '@mui/material';
import { Close, FolderOpen, FolderOpenOutlined, MoreHoriz, Search, Save, SaveAlt, Add, Schedule, VerticalSplitOutlined, EditOutlined, VisibilityOutlined, ViewSidebarOutlined, TocOutlined, KeyboardDoubleArrowLeft, KeyboardDoubleArrowRight, KeyboardDoubleArrowUp, LinkOutlined, Refresh } from '@mui/icons-material';

import { RecentFile } from '../types/recentFiles';
import { storeApi } from '../api/storeApi';
import { Tab } from '../types/tab';
import { FolderTreeDisplayMode } from '../types/folderTree';
import { formatKeyboardShortcut } from '../utils/platform';
import { TerminalOutlined } from '@mui/icons-material';
import AgentMenuButton from './AgentMenu';
import CreateButton from './CreateButton';
import { useOverlayTitleBar } from '../hooks/useOverlayTitleBar';
import { requestSearch } from '../utils/editorSearch';
import { getFileKind } from '../utils/fileTypes';
import { HEADER_HEIGHT_PX, WINDOW_BUTTONS_PX } from '../constants/layout';
import BotMenuButton from './bots/BotMenu';
import { isOnLeft, reachesHeader, terminalStore, useTerminalState } from '../utils/terminalStore';
import { Tooltip } from '@mui/material';

interface AppHeaderProps {
  // State
  viewMode: 'split' | 'editor' | 'preview';
  tabs: Tab[];
  activeTab: Tab | null;
  // Whether the outline is currently showing (drives the button's lit/dimmed state).
  outlineActive: boolean;
  /** The address bar above the file is shown. */
  addressOpen?: boolean;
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
  onViewModeChange: (newViewMode: 'split' | 'editor' | 'preview') => void;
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
  onOutlineToggle: () => void;
  onFolderTreeToggle: () => void;
  onAddressToggle?: () => void;
  /** Reads the file on screen again. */
  onRefreshFile?: () => Promise<void>;

  // Translation
  t: (key: string, options?: Record<string, string | number>) => string;
}

/** The part of the header above the file view has too little room for the tabs and all buttons. */
const NARROW = '@container (max-width: 520px)';

const VIEW_MODES = [
  { mode: 'split', label: 'buttons.splitView', Icon: VerticalSplitOutlined },
  { mode: 'editor', label: 'buttons.editorOnly', Icon: EditOutlined },
  { mode: 'preview', label: 'buttons.previewOnly', Icon: VisibilityOutlined },
] as const;

/** Turns once, so that it can be seen to have worked when the file is the same. */
const RefreshButton: React.FC<{ disabled: boolean; onClick?: () => Promise<void>; label: string }> = ({ disabled, onClick, label }) => {
  const [turns, setTurns] = useState(0);
  return (
    <Tooltip title={label}>
      <span>
        <IconButton color="inherit" aria-label={label} disabled={disabled} onClick={() => { setTurns((count) => count + 1); void onClick?.(); }}>
          <Refresh sx={{ transform: `rotate(${turns * 360}deg)`, transition: 'transform 0.5s', '@media (prefers-reduced-motion: reduce)': { transition: 'none' } }} />
        </IconButton>
      </span>
    </Tooltip>
  );
};

/** The view modes behind one button. */
const ViewModeButton: React.FC<{ viewMode: AppHeaderProps['viewMode']; onChange: AppHeaderProps['onViewModeChange']; t: AppHeaderProps['t'] }> = ({ viewMode, onChange, t }) => {
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const { Icon } = VIEW_MODES.find(({ mode }) => mode === viewMode) ?? VIEW_MODES[1];
  const label = t('settings.viewMode.title');
  return (
    <>
      <Tooltip title={label}>
        <IconButton color="inherit" aria-label={label} onClick={(e) => setMenu(e.currentTarget)} sx={{ mr: 0.5 }}><Icon /></IconButton>
      </Tooltip>
      <Menu anchorEl={menu} open={Boolean(menu)} onClose={() => setMenu(null)}>
        {VIEW_MODES.map(({ mode, label: name, Icon: ModeIcon }) => (
          <MenuItem key={mode} dense selected={mode === viewMode} onClick={() => { setMenu(null); onChange(mode); }}>
            <ModeIcon sx={{ mr: 1, fontSize: 18 }} />
            {t(name)}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
};

const AppHeader: React.FC<AppHeaderProps> = ({
  viewMode,
  tabs,
  activeTab,
  outlineActive,
  addressOpen = false,
  folderTreePanelOpen,
  folderTreeDisplayMode,
  tabSlotRef,
  terminalSlotRef,
  leftWidth = 0,
  onViewModeChange,
  onCloseAllTabs,
  onCloseSavedTabs,
  onNewTab,
  onOpenFile,
  onOpenFolder,
  onSaveFile,
  onSaveFileAs,
  onSaveWithVariables,
  onRecentFileSelect,
  onOutlineToggle,
  onFolderTreeToggle,
  onAddressToggle,
  onRefreshFile,
  t,
}) => {
  const [recentFiles, setRecentFiles] = useState<RecentFile[]>([]);
  // Plain text has no preview, so it is always shown in the editor
  const fileKind = getFileKind(activeTab?.filePath);
  const editorShown = Boolean(activeTab) && fileKind !== 'image' && (viewMode !== 'preview' || fileKind === 'text');
  const [fileMenu, setFileMenu] = useState<HTMLElement | null>(null);
  const closeMenu = () => setFileMenu(null);
  // Pinned tabs stay open, so they do not count as closable
  const closable = tabs.filter((tab) => !tab.isPinned);
  const terminal = useTerminalState();
  const { visible: terminalVisible, position, viewerHidden } = terminal;
  const terminalOnTop = reachesHeader(terminal);
  const terminalOnLeft = isOnLeft(terminal);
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
          '& .MuiToggleButton-root': { py: '2px', px: '6px' },
        }}
      >
        {/* Above the folder panel */}
        <Box sx={{ display: 'flex', alignItems: 'center', flexShrink: 0, boxSizing: 'border-box', minWidth: `${Math.max(0, leftWidth - folderStart)}px`, pl: terminalOnLeft ? 1 : 0, pr: 0.5 }}>
          {/* The title that the window no longer shows */}
          <Box sx={{ flex: 1, pr: overlayTitleBar ? 1 : 0, whiteSpace: 'nowrap', cursor: 'default', userSelect: 'none', typography: 'body2', fontSize: '0.8125rem', fontWeight: 600 }}>
            {overlayTitleBar && t('app.title')}
          </Box>
          {folderTreeDisplayMode !== 'off' && (
            <Tooltip title={t('folderTree.toggleExplorer')}>
              <IconButton color="inherit" aria-label={t('folderTree.toggleExplorer')} onClick={onFolderTreeToggle} sx={{ mr: 0.5, opacity: folderTreePanelOpen ? 1 : 0.5 }}>
                {/* Drawn with the panel on the right */}
                <ViewSidebarOutlined sx={{ transform: 'scaleX(-1)' }} />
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
          {!viewerHidden && (
            <>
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
                  mr: 0.5,
                  // Where the file view is narrow, one button with a menu takes its place
                  [NARROW]: { display: 'none' },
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
              <Box sx={{ display: 'none', [NARROW]: { display: 'block' } }}>
                <ViewModeButton viewMode={viewMode} onChange={onViewModeChange} t={t} />
              </Box>
              <RefreshButton label={t('folderTree.refresh')} disabled={!activeTab?.filePath || activeTab.isNew} onClick={onRefreshFile} />
              <Tooltip title={t('address.toggle')}>
                <IconButton color="inherit" aria-label={t('address.toggle')} aria-pressed={addressOpen} onClick={onAddressToggle} sx={{ opacity: addressOpen ? 1 : 0.5 }}>
                  <LinkOutlined />
                </IconButton>
              </Tooltip>
              <Tooltip title={`${t('search.open')} (${formatKeyboardShortcut('F')})`}>
                <span>
                  <IconButton color="inherit" aria-label={t('search.open')} disabled={!editorShown} onClick={requestSearch}>
                    <Search />
                  </IconButton>
                </span>
              </Tooltip>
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
              {terminalVisible && (
                <Tooltip title={t('terminal.hideViewer')}>
                  <IconButton color="inherit" aria-label={t('terminal.hideViewer')} onClick={() => terminalStore.setViewerHidden(true)} sx={{ mr: 0.5 }}>
                    {/* Folds away from the terminal */}
                    {terminalOnLeft ? <KeyboardDoubleArrowRight /> : position === 'right' ? <KeyboardDoubleArrowLeft /> : <KeyboardDoubleArrowUp />}
                  </IconButton>
                </Tooltip>
              )}
            </>
          )}
        </Box>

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