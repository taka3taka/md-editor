import React, { useState, useCallback, useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { Box, Typography, Drawer } from '@mui/material';
import Editor from './Editor';
import Preview from './Preview';
import TabBar from './TabBar';
import OutlinePanel from './OutlinePanel';
import FolderTreePanel from './FolderTreePanel';
import ZoomControl, { type ZoomControlProps } from './ZoomControl';
import { useZoomGestures } from '../hooks/useZoomGestures';
import AddressBar from './AddressBar';
import FileToolbar, { RefreshButton } from './FileToolbar';
import FileTextSearchDialog from './search/FileTextSearchDialog';
import EmptyState from './EmptyState';
import { Tab } from '../types/tab';
import { desktopApi } from '../api/desktopApi';
import { OutlineDisplayMode } from '../types/outline';
import { FolderTreeDisplayMode, FolderTreeNode } from '../types/folderTree';
import { RenderingSettings, PreviewSettings, PreviewDirection, ScrollSyncMode } from '../types/settings';
import type { SettingsFocusTarget } from '../types/settingsFocus';
import { useOutlineHeadings } from '../hooks/useOutlineHeadings';
import { getFileKind } from '../utils/fileTypes';
import HtmlPreview from './HtmlPreview';
import ImageView from './ImageView';
import TerminalPanel, { focusTerminal } from './TerminalPanel';
import { useBots } from './bots/BotMenu';
import BotHome from './bots/BotHome';
import BotDialog from './bots/BotDialog';
import BotProposal from './bots/BotProposal';
import { MadeNotice } from './CreateButton';
import TrayBridge from './TrayBridge';
import { botStore, useBotState } from '../utils/botStore';
import TitleBarSpace from './TitleBarSpace';
import { isOnLeft, terminalStore, useTerminalState } from '../utils/terminalStore';
import { dirnameOf } from '../utils/imagePathResolver';
import { useResizableSidebar, useSidebarWidthDrag } from '../hooks/useResizableSidebar';
import { DRAWER_WIDTH_PX, LAYOUT_SETTLE_DELAY_MS, SIDEBAR_DIVIDER_HEIGHT_PX } from '../constants/layout';
import { isDarkTheme, ThemeName } from '../themes';

/** After everything else that takes the keyboard at the start. */
const TERMINAL_FOCUS_DELAY_MS = 400;

interface AppContentProps {
  // State
  tabLayout: 'horizontal' | 'vertical';
  viewMode: 'split' | 'editor' | 'preview';
  // Vertical-tab sidebar pinned (fixed) vs hover/auto-hide.
  tabSidebarPinned: boolean;
  onToggleSidebarPinned: () => void;
  // Vertical-tab sidebar width (px), user-resizable by dragging the right edge.
  tabSidebarWidth: number;
  onTabSidebarWidthChange: (width: number) => void;
  // 臨 (Rin) focus mode active — hides all chrome.
  rinActive: boolean;
  /** Where the header has room for the tabs; without it they are above the editor. */
  tabSlot?: HTMLElement | null;
  /** The same for the heading of the terminal. */
  terminalSlot?: HTMLElement | null;
  // 臨 editor width: false = 1000px centered, true = full width (minus the button gutter).
  rinFullWidth: boolean;
  tabs: Tab[];
  activeTabId: string | null;
  activeTab: Tab | null;
  theme: string;
  globalVariables: Record<string, string>;
  currentZoom: number;
  /** Counts how often the user had the file read again. */
  fileRevision?: number;
  onZoomChange?: (zoom: number) => void;
  zoomControl?: ZoomControlProps;
  isInitialized: boolean;
  isSettingsLoaded: boolean;

  // Rendering settings
  renderingSettings?: RenderingSettings;

  // Preview settings (table layout, etc.)
  previewSettings?: PreviewSettings;

  // Resolved preview text direction + persistence callback for the header toggle (#499)
  previewDirection?: PreviewDirection;
  onPreviewDirectionChange?: (direction: PreviewDirection) => void;

  // Editor settings
  editorSettings?: {
    fontSize: number;
    fontFamily: string;
    showLineNumbers: boolean;
    tabSize: number;
    wordWrap: boolean;
    minimap: boolean;
    showFormattingBar: boolean;
    showWhitespace: boolean;
    tableConversion: 'auto' | 'confirm' | 'off';
  };

  // Scroll sync between editor and preview in split view
  scrollSyncMode: ScrollSyncMode;

  // Outline
  outlineDisplayMode: OutlineDisplayMode;
  // Master on/off (persisted). When false the outline never renders.
  outlineEnabled: boolean;
  outlinePanelOpen: boolean;
  onOutlinePanelClose: () => void;

  // Folder tree
  folderTreeDisplayMode: FolderTreeDisplayMode;
  folderTreePanelOpen: boolean;
  folderTreeRootFolderName: string | null;
  folderTree: FolderTreeNode[];
  folderTreeIsLoading: boolean;
  onFolderTreeFileClick: (filePath: string) => void;
  onFolderTreeToggleExpand: (nodePath: string) => void;
  /** The address bar is shown. */
  addressOpen?: boolean;
  onAddressToggle?: () => void;
  /** Reads the file on screen again. */
  onRefreshFile?: () => Promise<void>;
  onViewModeChange?: (mode: 'split' | 'editor' | 'preview') => void;
  onOutlineToggle?: () => void;
  onOpenFolderAt?: (path: string) => void;
  onFolderTreeOpenFolder: () => void;
  onFolderTreeCloseFolder: () => void;
  onFolderTreeRefresh: () => void;
  onFolderTreeToggleAll?: () => void;
  onFolderTreeCreate?: (parentPath: string, name: string, isDirectory: boolean) => Promise<string>;
  onFolderTreePanelClose: () => void;
  onRenameRequest?: (filePath: string) => void;
  onRevealRequest?: (filePath: string) => void;
  onCopyPaths?: (paths: string[]) => void;
  onDeleteRequest?: (paths: string[]) => void;
  onMovePaths?: (paths: string[], targetDir: string) => void;
  folderTreeRootPath?: string | null;
  onTabRename?: (tabId: string) => void;
  onToggleTabPinned?: (tabId: string) => void;
  onCopyFilePath?: (tabId: string) => void;
  onCopyFileName?: (tabId: string) => void;
  onRevealInFileManager?: (tabId: string) => void;
  onCloseOtherTabs?: (tabId: string) => void;
  onCloseTabsToRight?: (tabId: string) => void;
  onCloseAllTabs?: () => void;
  tabCloseButtonPosition?: 'left' | 'right';
  tabNewButtonPosition?: 'top' | 'bottom';

  // Handlers
  onTabChange: (tabId: string) => void;
  onTabClose: (tabId: string) => void;
  onNewTab: () => void;
  onOpenFile: () => void;
  onRecentFileSelect: (filePath: string) => void;
  onTabReorder: (tabs: Tab[]) => void;
  onContentChange: (content: string) => void;
  onStatusChange: (status: { line: number; column: number; totalCharacters: number; selectedCharacters: number; totalWords: number; selectedWords: number }) => void;
  onSnackbar: (message: string, severity: 'success' | 'error' | 'warning') => void;
  onTableConversionSettingChange?: (newSetting: 'auto' | 'confirm' | 'off') => void;
  onOpenSettings?: (target?: SettingsFocusTarget) => void;
  focusRequestId?: number;

  // Translation
  t: (key: string, options?: Record<string, string | number>) => string;
}

const AppContent: React.FC<AppContentProps> = ({
  tabLayout,
  viewMode,
  tabSidebarPinned,
  onToggleSidebarPinned,
  tabSidebarWidth,
  onTabSidebarWidthChange,
  rinActive,
  tabSlot,
  terminalSlot,
  rinFullWidth,
  tabs,
  activeTabId,
  activeTab,
  theme,
  globalVariables,
  currentZoom,
  fileRevision = 0,
  onZoomChange,
  zoomControl,
  isInitialized,
  isSettingsLoaded,
  renderingSettings,
  previewSettings,
  previewDirection,
  onPreviewDirectionChange,
  editorSettings,
  scrollSyncMode,
  outlineDisplayMode,
  outlineEnabled,
  outlinePanelOpen,
  onOutlinePanelClose,
  folderTreeDisplayMode,
  folderTreePanelOpen,
  folderTreeRootFolderName,
  folderTree,
  folderTreeIsLoading,
  onFolderTreeFileClick,
  onFolderTreeToggleExpand,
  addressOpen = false,
  onAddressToggle,
  onRefreshFile,
  onViewModeChange,
  onOutlineToggle,
  onOpenFolderAt,
  onFolderTreeOpenFolder,
  onFolderTreeCloseFolder,
  onFolderTreeRefresh,
  onFolderTreeToggleAll,
  onFolderTreeCreate,
  onFolderTreePanelClose,
  onRenameRequest,
  onRevealRequest,
  onCopyPaths,
  onDeleteRequest,
  onMovePaths,
  folderTreeRootPath,
  onTabRename,
  onToggleTabPinned,
  onCopyFilePath,
  onCopyFileName,
  onRevealInFileManager,
  onCloseOtherTabs,
  onCloseTabsToRight,
  onCloseAllTabs,
  tabCloseButtonPosition,
  tabNewButtonPosition,
  onTabChange,
  onTabClose,
  onNewTab,
  onOpenFile,
  onRecentFileSelect,
  onTabReorder,
  onContentChange,
  onStatusChange,
  onSnackbar,
  onTableConversionSettingChange,
  onOpenSettings,
  focusRequestId,
  t,
}) => {
  const scrollFractionMap = useRef<Map<string, number>>(new Map());
  const activeTabIdRef = useRef(activeTabId);
  activeTabIdRef.current = activeTabId;
  // Track which side initiated the scroll so the originating side ignores its own update
  // (prevents bidirectional sync from feedback-looping).
  const [scrollState, setScrollState] = useState<{ fraction: number; source: 'editor' | 'preview' | 'restore' }>({ fraction: 0, source: 'restore' });
  // headingIndex is the heading's ordinal in the outline; the editor scrolls by
  // lineNumber, the preview (which has no editor to drive) scrolls to the
  // matching heading element by index (#376).
  const [revealLineRequest, setRevealLineRequest] = useState<{ lineNumber: number; headingIndex: number; requestId: number }>({ lineNumber: 0, headingIndex: 0, requestId: 0 });
  // The last request that was carried out, or came when there was only the preview.
  // An editor that is opened later must not jump to it.
  const [revealedId, setRevealedId] = useState(0);
  const [textSearchOpen, setTextSearchOpen] = useState(false);
  /** A line to go to as soon as its file is the one that is shown. */
  const [lineToShow, setLineToShow] = useState<{ path: string; line: number } | null>(null);
  // Whether the auto-hide vertical sidebar overlay is currently slid in (hover).
  const [sidebarOverlayOpen, setSidebarOverlayOpen] = useState(false);

  const terminalState = useTerminalState();
  const { position: terminalPosition, viewerHidden: viewerPutAway } = terminalState;
  const terminalOnLeft = isOnLeft(terminalState) && !rinActive;
  const viewerHidden = viewerPutAway && !rinActive;
  useBots();
  const contentRef = useRef<HTMLElement>(null);
  useZoomGestures(contentRef, currentZoom, onZoomChange);
  const { selected: selectedBot } = useBotState();
  const botShown = selectedBot !== null && !rinActive;
  const fileKind = getFileKind(activeTab?.filePath);
  // Plain text files have nothing to preview, so they always show the editor
  // without changing the user's chosen view mode.
  // Images are only shown.
  const effectiveViewMode = fileKind === 'text' ? 'editor' : fileKind === 'image' ? 'preview' : viewMode;
  const headings = useOutlineHeadings(fileKind === 'markdown' ? activeTab?.content : undefined);

  // Restore scroll position when switching tabs
  useEffect(() => {
    if (activeTabId) {
      setScrollState({ fraction: scrollFractionMap.current.get(activeTabId) ?? 0, source: 'restore' });
    }
  }, [activeTabId]);

  // Clean up scroll entries for closed tabs
  useEffect(() => {
    const currentTabIds = new Set(tabs.map(t => t.id));
    for (const key of scrollFractionMap.current.keys()) {
      if (!currentTabIds.has(key)) {
        scrollFractionMap.current.delete(key);
      }
    }
  }, [tabs]);

  // Use ref for activeTabId to avoid stale closure in Editor's scroll listener.
  // Editor.tsx registers onScrollChange once at mount, so the callback reference must be stable.
  const handleEditorScrollChange = useCallback((fraction: number) => {
    setScrollState({ fraction, source: 'editor' });
    const tabId = activeTabIdRef.current;
    if (tabId) {
      scrollFractionMap.current.set(tabId, fraction);
    }
  }, []);

  const handlePreviewScrollChange = useCallback((fraction: number) => {
    setScrollState({ fraction, source: 'preview' });
    const tabId = activeTabIdRef.current;
    if (tabId) {
      scrollFractionMap.current.set(tabId, fraction);
    }
  }, []);

  // Per-side scroll value for split view: undefined means "do not push update to this side".
  const editorScrollFraction = scrollSyncMode === 'bidirectional' && scrollState.source === 'preview'
    ? scrollState.fraction
    : undefined;
  const previewSplitScrollFraction = scrollSyncMode !== 'off' && scrollState.source !== 'preview'
    ? scrollState.fraction
    : undefined;

  const handleHeadingClick = useCallback((lineNumber: number, headingIndex: number) => {
    setRevealLineRequest(prev => ({ lineNumber, headingIndex, requestId: prev.requestId + 1 }));
  }, []);

  useEffect(() => {
    if (effectiveViewMode === 'preview') setRevealedId(revealLineRequest.requestId);
  }, [effectiveViewMode, revealLineRequest.requestId]);
  useEffect(() => {
    if (!lineToShow || activeTab?.filePath !== lineToShow.path) return undefined;
    // The file view may have been hidden until now
    const timer = setTimeout(() => {
      handleHeadingClick(lineToShow.line, -1);
      setLineToShow(null);
    }, LAYOUT_SETTLE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [lineToShow, activeTab?.filePath, handleHeadingClick]);

  // 臨 (Rin) focus mode hides all chrome (tabs, outline, folder tree, etc.).
  // `outlineEnabled` is the persisted master switch; when off the outline never shows.
  // The header button opens and closes it through the transient `outlinePanelOpen`.
  const showPersistentOutline = fileKind === 'markdown' && outlineEnabled && outlinePanelOpen && outlineDisplayMode === 'persistent' && activeTab && !rinActive;
  const showOverlayOutline = fileKind === 'markdown' && outlineEnabled && outlineDisplayMode === 'overlay' && activeTab && !rinActive;

  const showPersistentFolderTree =
    folderTreeDisplayMode === 'persistent' &&
    folderTreePanelOpen &&
    !rinActive;
  const showOverlayFolderTree = folderTreeDisplayMode === 'overlay' && !rinActive;

  // When persistent folder tree is active with vertical tabs, the sidebar also hosts the folder tree.
  const sidebarHasFolderTree = showPersistentFolderTree && tabLayout === 'vertical';
  // Auto-hide (hover) mode applies to the whole vertical sidebar — with or without the folder
  // tree — so toggling the folder tree never changes the pin/hover behavior.
  const sidebarHoverMode = tabLayout === 'vertical' && !tabSidebarPinned && !rinActive;
  // Fixed merged sidebar (tabs + folder tree): vertical, has folder tree, pinned.
  const showMergedLeftSidebar = sidebarHasFolderTree && tabSidebarPinned;
  // Fixed standalone vertical tab bar: vertical, no folder tree, pinned.
  const showStandaloneVerticalTabs = tabLayout === 'vertical' && !sidebarHasFolderTree && tabSidebarPinned && !rinActive;

  // Resizable divider state for merged sidebar
  const {
    sidebarRef,
    topSectionHeight: tabSectionHeight,
    bottomCollapsed: explorerCollapsed,
    isDragging,
    toggleBottomCollapsed: handleExplorerHeaderClick,
    handleDividerMouseDown,
  } = useResizableSidebar();

  // Arc-style width drag on the pinned sidebar's right edge: free resize within
  // bounds, unpin (collapse to hover mode) when dragged below the threshold.
  const { isResizingWidth, handleWidthResizeMouseDown } = useSidebarWidthDrag({
    width: tabSidebarWidth,
    onWidthChange: onTabSidebarWidthChange,
    onCollapse: onToggleSidebarPinned,
    onRight: terminalOnLeft,
  });

  // Right-edge drag handle overlaid on the pinned sidebar (not shown in the
  // hover overlay: an auto-hidden sidebar has no persistent edge to grab).
  const widthResizeHandle = (
    <Box
      data-testid="sidebar-width-resize-handle"
      onMouseDown={handleWidthResizeMouseDown}
      sx={{
        position: 'absolute',
        top: 0,
        bottom: 0,
        [terminalOnLeft ? 'left' : 'right']: 0,
        width: 5,
        cursor: 'col-resize',
        zIndex: 10,
        bgcolor: isResizingWidth ? 'primary.main' : 'transparent',
        '&:hover': { bgcolor: 'primary.main' },
        transition: 'background-color 0.15s',
      }}
    />
  );

  // Same drag for the folder panel shown beside horizontal tabs. It shares the
  // saved sidebar width, and stops at the minimum instead of collapsing.
  const folderPanelResize = useSidebarWidthDrag({
    width: tabSidebarWidth,
    onWidthChange: onTabSidebarWidthChange,
    onRight: terminalOnLeft,
  });
  // The lists are on the outside: with the terminal on the left, the folder goes to the right
  const folderSide = { order: terminalOnLeft ? 1 : 0 };

  // The terminals that came back are what one goes on with
  useEffect(() => {
    if (!isInitialized || !isSettingsLoaded) return undefined;
    const timer = setTimeout(focusTerminal, TERMINAL_FOCUS_DELAY_MS);
    return () => clearTimeout(timer);
  }, [isInitialized, isSettingsLoaded]);

  // New terminals start in the open folder, else next to the active file
  const activePath = activeTab?.filePath;
  useEffect(() => {
    terminalStore.setDefaultCwd(folderTreeRootPath ?? (activePath ? dirnameOf(activePath) : undefined));
  }, [folderTreeRootPath, activePath]);

  // Opening or switching files, or changing the view mode, brings the file view back.
  // The tabs restored at startup do not count.
  const seenView = useRef<string | null>(null);
  useEffect(() => {
    if (!isInitialized || !isSettingsLoaded) return;
    const view = `${activeTabId}|${viewMode}`;
    if (seenView.current !== null && seenView.current !== view) {
      terminalStore.setViewerHidden(false);
      botStore.select(null);
    }
    seenView.current = view;
  }, [isInitialized, isSettingsLoaded, activeTabId, viewMode]);

  // Picking the file that is already open changes nothing above, so ask for it here
  const openFromTree = (filePath: string) => {
    botStore.select(null);
    terminalStore.setViewerHidden(false);
    onFolderTreeFileClick(filePath);
  };

  // The tabs stay in the header while the file view is hidden; picking one, even the active one, brings it back
  const showTab = (tabId: string) => {
    botStore.select(null);
    terminalStore.setViewerHidden(false);
    onTabChange(tabId);
  };
  const refreshButton = <RefreshButton disabled={!activePath || Boolean(activeTab?.isNew)} onClick={onRefreshFile} />;
  const tabBar = tabLayout === 'horizontal' && !rinActive && (
    <TabBar
      tabs={tabs}
      activeTabId={activeTabId}
      onTabChange={showTab}
      onTabClose={onTabClose}
      onNewTab={onNewTab}
      onTabReorder={onTabReorder}
      onTabRename={onTabRename}
      onToggleTabPinned={onToggleTabPinned}
      onCopyFilePath={onCopyFilePath}
      onCopyFileName={onCopyFileName}
      onRevealInFileManager={onRevealInFileManager}
      onCloseOtherTabs={onCloseOtherTabs}
      onCloseTabsToRight={onCloseTabsToRight}
      onCloseAllTabs={onCloseAllTabs}
      closeButtonPosition={tabCloseButtonPosition}
      layout={tabLayout}
      inHeader={Boolean(tabSlot)}
    />
  );

  // Force Monaco Editor to recalculate layout when persistent panels toggle
  useEffect(() => {
    const timer = setTimeout(() => {
      window.dispatchEvent(new Event('resize'));
    }, LAYOUT_SETTLE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [outlineEnabled, outlinePanelOpen, outlineDisplayMode, folderTreePanelOpen, folderTreeDisplayMode, viewerHidden]);

  // Vertical sidebar body, shared by the fixed sidebar and the hover overlay so the
  // pin/hover behavior is identical whether or not the folder tree is merged in.
  // `inOverlay` makes selecting a tab/file also dismiss the overlay.
  const renderVerticalSidebarBody = (inOverlay: boolean) => {
    const afterSelect = inOverlay ? () => setSidebarOverlayOpen(false) : undefined;
    const handleTabChange = (tabId: string) => {
      onTabChange(tabId);
      afterSelect?.();
    };
    const tabBar = (
      <TabBar
        tabs={tabs}
        activeTabId={activeTabId}
        onTabChange={handleTabChange}
        onTabClose={onTabClose}
        onNewTab={onNewTab}
        onTabReorder={onTabReorder}
        onTabRename={onTabRename}
        onToggleTabPinned={onToggleTabPinned}
        onCopyFilePath={onCopyFilePath}
        onCopyFileName={onCopyFileName}
        onRevealInFileManager={onRevealInFileManager}
        onCloseOtherTabs={onCloseOtherTabs}
        onCloseTabsToRight={onCloseTabsToRight}
        onCloseAllTabs={onCloseAllTabs}
        closeButtonPosition={tabCloseButtonPosition}
        newButtonPosition={tabNewButtonPosition}
        layout="vertical"
        embedded
        tabSidebarPinned={tabSidebarPinned}
        onToggleSidebarPinned={onToggleSidebarPinned}
      />
    );
    if (!sidebarHasFolderTree) return tabBar;
    return (
      <>
        {/* Open Editors section (vertical tabs) */}
        <Box sx={{
          height: tabSectionHeight,
          minHeight: 0,
          overflow: 'hidden',
          transition: isDragging ? 'none' : 'height 0.2s ease',
        }}>
          {tabBar}
        </Box>
        {/* Draggable divider */}
        <Box
          onMouseDown={handleDividerMouseDown}
          sx={{
            height: SIDEBAR_DIVIDER_HEIGHT_PX,
            cursor: 'row-resize',
            flexShrink: 0,
            bgcolor: 'divider',
            '&:hover': { bgcolor: 'primary.main' },
            transition: 'background-color 0.15s',
          }}
        />
        {/* Explorer section */}
        <Box sx={{ flex: 1, minHeight: 0, overflow: 'hidden' }}>
          <FolderTreePanel
            rootFolderName={folderTreeRootFolderName}
            tree={folderTree}
            isLoading={folderTreeIsLoading}
            activeFilePath={activeTab?.filePath}
            onFileClick={(filePath) => {
              openFromTree(filePath);
              afterSelect?.();
            }}
            onToggleExpand={onFolderTreeToggleExpand}
            onOpenFolder={onFolderTreeOpenFolder}
            onCloseFolder={onFolderTreeCloseFolder}
            onRefresh={onFolderTreeRefresh}
            rootPath={folderTreeRootPath}
            onToggleAll={onFolderTreeToggleAll}
            onSearchText={() => setTextSearchOpen(true)}
            onCreate={onFolderTreeCreate}
            onClose={onFolderTreePanelClose}
            onHeaderClick={handleExplorerHeaderClick}
            collapsed={explorerCollapsed}
            width={tabSidebarWidth}
            onRight={terminalOnLeft}
            onRenameRequest={onRenameRequest}
            onRevealRequest={onRevealRequest}
            onCopyPaths={onCopyPaths}
            onDeleteRequest={onDeleteRequest}
            onMovePaths={onMovePaths}
          />
        </Box>
      </>
    );
  };

  return (
    <Box sx={{ display: 'flex', flex: 1, overflow: 'hidden', position: 'relative' }}>
      <BotDialog />
      <BotProposal />
      <MadeNotice />
      <TrayBridge />
      <FileTextSearchDialog
        open={textSearchOpen}
        onClose={() => setTextSearchOpen(false)}
        rootPath={folderTreeRootPath}
        onSearch={desktopApi.searchFileTexts}
        onStop={() => void desktopApi.stopSearchFileTexts()}
        onPickFolder={desktopApi.openFolder}
        onOpenFile={(path, line) => {
          setTextSearchOpen(false);
          openFromTree(path);
          setLineToShow(line === undefined ? null : { path, line });
        }}
      />
      {/* Merged left sidebar (fixed): vertical tabs + folder tree */}
      {showMergedLeftSidebar && (
        <Box
          ref={sidebarRef}
          sx={{
            ...folderSide,
            position: 'relative',
            width: tabSidebarWidth,
            minWidth: tabSidebarWidth,
            display: 'flex',
            flexDirection: 'column',
            height: '100%',
            [terminalOnLeft ? 'borderLeft' : 'borderRight']: 1,
            borderColor: 'divider',
            bgcolor: 'background.paper',
            overflow: 'hidden',
          }}
        >
          {renderVerticalSidebarBody(false)}
          {widthResizeHandle}
        </Box>
      )}

      {/* Standalone vertical tab bar (pinned/fixed) */}
      {showStandaloneVerticalTabs && (
        <Box sx={{ ...folderSide, position: 'relative', display: 'flex', flexShrink: 0 }}>
          <TabBar
            tabs={tabs}
            activeTabId={activeTabId}
            onTabChange={onTabChange}
            onTabClose={onTabClose}
            onNewTab={onNewTab}
            onTabReorder={onTabReorder}
            onTabRename={onTabRename}
            onToggleTabPinned={onToggleTabPinned}
            onCopyFilePath={onCopyFilePath}
            onCopyFileName={onCopyFileName}
            onRevealInFileManager={onRevealInFileManager}
            onCloseOtherTabs={onCloseOtherTabs}
            onCloseTabsToRight={onCloseTabsToRight}
            onCloseAllTabs={onCloseAllTabs}
            closeButtonPosition={tabCloseButtonPosition}
            newButtonPosition={tabNewButtonPosition}
            layout={tabLayout}
            tabSidebarPinned={tabSidebarPinned}
            onToggleSidebarPinned={onToggleSidebarPinned}
            width={tabSidebarWidth}
          />
          {widthResizeHandle}
        </Box>
      )}

      {/* Auto-hide (hover) vertical tab sidebar: left-edge zone + nub + sliding overlay */}
      {sidebarHoverMode && (
        <>
          <Box
            onMouseEnter={() => setSidebarOverlayOpen(true)}
            sx={{
              position: 'absolute',
              left: 0,
              top: 0,
              bottom: 0,
              width: 12,
              zIndex: 1100,
              display: 'flex',
              alignItems: 'center',
            }}
          >
            {/* Discoverability nub */}
            <Box
              sx={{
                width: 8,
                height: 80,
                borderRadius: 1,
                bgcolor: 'primary.main',
                opacity: sidebarOverlayOpen ? 0 : 1,
                transition: 'opacity 0.2s',
              }}
            />
          </Box>
          <Box
            ref={sidebarHasFolderTree ? sidebarRef : undefined}
            onMouseLeave={() => setSidebarOverlayOpen(false)}
            sx={{
              position: 'absolute',
              left: 0,
              top: 0,
              bottom: 0,
              width: tabSidebarWidth,
              zIndex: 1101,
              bgcolor: 'background.paper',
              borderRight: 1,
              borderColor: 'divider',
              boxShadow: 6,
              display: 'flex',
              flexDirection: 'column',
              transform: sidebarOverlayOpen ? 'translateX(0)' : 'translateX(-100%)',
              transition: 'transform 0.2s ease',
            }}
          >
            {renderVerticalSidebarBody(true)}
          </Box>
        </>
      )}

      {/* Standalone persistent folder tree (horizontal tab mode) */}
      {showPersistentFolderTree && tabLayout === 'horizontal' && (
        <Box sx={{ ...folderSide, position: 'relative', display: 'flex', flexShrink: 0 }}>
          <FolderTreePanel
            rootFolderName={folderTreeRootFolderName}
            tree={folderTree}
            isLoading={folderTreeIsLoading}
            activeFilePath={activeTab?.filePath}
            onFileClick={openFromTree}
            onToggleExpand={onFolderTreeToggleExpand}
            onOpenFolder={onFolderTreeOpenFolder}
            onCloseFolder={onFolderTreeCloseFolder}
            onRefresh={onFolderTreeRefresh}
            rootPath={folderTreeRootPath}
            onToggleAll={onFolderTreeToggleAll}
            onSearchText={() => setTextSearchOpen(true)}
            onCreate={onFolderTreeCreate}
            width={tabSidebarWidth}
            onRight={terminalOnLeft}
            onRenameRequest={onRenameRequest}
            onRevealRequest={onRevealRequest}
            onCopyPaths={onCopyPaths}
            onDeleteRequest={onDeleteRequest}
            onMovePaths={onMovePaths}
          />
          {/* Straddles the border so it does not cover the list's scrollbar. */}
          <Box
            data-testid="folder-panel-width-resize-handle"
            onMouseDown={folderPanelResize.handleWidthResizeMouseDown}
            sx={{
              position: 'absolute',
              top: 0,
              bottom: 0,
              [terminalOnLeft ? 'left' : 'right']: -3,
              width: 6,
              cursor: 'col-resize',
              zIndex: 10,
              bgcolor: folderPanelResize.isResizingWidth ? 'primary.main' : 'transparent',
              '&:hover': { bgcolor: 'primary.main' },
              transition: 'background-color 0.15s',
            }}
          />
        </Box>
      )}

      {/* The terminal sits below or beside the editor. Only the direction
          changes, so moving it does not restart the shells. On the left it goes
          before the files, and the folder after them, so this box steps out of the way. */}
      <Box sx={{ display: terminalOnLeft ? 'contents' : 'flex', flexDirection: terminalPosition === 'right' ? 'row' : 'column', flex: 1, minWidth: 0, overflow: 'hidden' }}>
      {/* Hidden rather than removed, so the editor keeps its state */}
      {tabSlot && createPortal(tabBar, tabSlot)}
      <Box data-testid="file-view" sx={{ display: viewerHidden ? 'none' : 'flex', flexDirection: 'column', flex: 1, minWidth: 0, minHeight: 0, overflow: 'hidden' }}>
        {!tabSlot && tabBar}
        {!rinActive && (
          <FileToolbar
            viewMode={viewMode}
            onViewModeChange={onViewModeChange}
            searchable={Boolean(activeTab) && effectiveViewMode !== 'preview' && !botShown}
            addressOpen={addressOpen}
            onAddressToggle={onAddressToggle}
            outlineActive={outlineEnabled && outlinePanelOpen}
            onOutlineToggle={onOutlineToggle}
          >
            {/* Without the row below it has its place here */}
            {!addressOpen && refreshButton}
          </FileToolbar>
        )}
        {addressOpen && !rinActive && !botShown && (
          <AddressBar
            path={activePath}
            onResolve={(text) => desktopApi.resolveAddress(text, [folderTreeRootPath, activePath && dirnameOf(activePath)].filter((folder) => folder != null && folder !== '') as string[])}
            onOpenFolder={onOpenFolderAt}
            onOpenFile={(path, line) => {
              openFromTree(path);
              setLineToShow(line === null ? null : { path, line });
            }}
          >
            {refreshButton}
          </AddressBar>
        )}
        {botShown && <BotHome onOpenFile={openFromTree} />}
        <Box ref={contentRef} sx={{ display: botShown ? 'none' : 'flex', flex: 1, overflow: 'hidden' }}>
          {!isInitialized || !isSettingsLoaded ? (
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'center', flex: 1 }}>
              <Typography variant="h6" color="text.secondary">
                {t('app.loading')}
              </Typography>
            </Box>
          ) : tabs.length === 0 ? (
            <EmptyState
              onNewTab={onNewTab}
              onOpenFile={onOpenFile}
              onRecentFileSelect={onRecentFileSelect}
              t={t}
            />
          ) : !activeTab ? (
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'center', flex: 1 }}>
              <Typography variant="h6" color="text.secondary">
                {t('app.loading')}
              </Typography>
            </Box>
          ) : (
            <>
              {effectiveViewMode === 'split' && (
                <>
                  <Box sx={{ flex: 1, minWidth: 0, overflow: 'hidden', borderRight: 1, borderColor: 'divider', boxSizing: 'border-box' }}>
                    <Editor
                      content={activeTab.content}
                      onChange={onContentChange}
                      darkMode={isDarkTheme(theme as ThemeName)}
                      theme={theme}
                      filePath={activeTab.filePath}
                      onStatusChange={onStatusChange}
                      zoomLevel={currentZoom}
                      focusRequestId={focusRequestId}
                      revealLineRequest={revealLineRequest.requestId > revealedId ? revealLineRequest : undefined}
                      onLineRevealed={setRevealedId}
                      fontSize={editorSettings?.fontSize}
                      fontFamily={editorSettings?.fontFamily}
                      showLineNumbers={editorSettings?.showLineNumbers}
                      tabSize={editorSettings?.tabSize}
                      wordWrap={editorSettings?.wordWrap}
                      minimap={editorSettings?.minimap}
                      showFormattingBar={editorSettings?.showFormattingBar}
                      showWhitespace={editorSettings?.showWhitespace}
                      tableConversion={editorSettings?.tableConversion}
                      onSnackbar={onSnackbar}
                      onTableConversionSettingChange={onTableConversionSettingChange}
                      onScrollChange={scrollSyncMode !== 'off' ? handleEditorScrollChange : undefined}
                      scrollFraction={editorScrollFraction}
                      tabs={tabs}
                      activeTabId={activeTabId}
                      onTabSwitch={onTabChange}
                      fileNotFound={
                        activeTab.isNew && activeTab.filePath
                          ? {
                              filePath: activeTab.filePath,
                              onClose: () => onTabClose(activeTab.id),
                            }
                          : undefined
                      }
                    />
                  </Box>
                  <Box sx={{ flex: 1, minWidth: 0, overflow: 'hidden', borderLeft: 1, borderColor: 'divider', boxSizing: 'border-box' }}>
                    {fileKind === 'html' ? (
                      <HtmlPreview key={`${activeTab.id}-${fileRevision}`} revision={fileRevision} content={activeTab.content} filePath={activeTab.filePath} zoomLevel={currentZoom} />
                    ) : (
                    <Preview
                      revision={fileRevision}
                      content={activeTab.content}
                      darkMode={isDarkTheme(theme as ThemeName)}
                      theme={theme}
                      globalVariables={globalVariables}
                      zoomLevel={currentZoom}
                      onContentChange={onContentChange}
                      scrollFraction={previewSplitScrollFraction}
                      onScrollChange={scrollSyncMode === 'bidirectional' ? handlePreviewScrollChange : undefined}
                      filePath={activeTab.filePath}
                      renderingSettings={renderingSettings}
                      previewSettings={previewSettings}
                      direction={previewDirection}
                      onDirectionChange={onPreviewDirectionChange}
                      viewMode="split"
                      onOpenSettings={onOpenSettings}
                    />
                    )}
                  </Box>
                </>
              )}
              {effectiveViewMode === 'editor' && (
                <Box sx={{
                  flex: 1,
                  minWidth: 0,
                  overflow: 'hidden',
                  ...(rinActive && (rinFullWidth
                    // Full width, but keep a gutter on the right so text never sits under the 臨 buttons.
                    ? { width: '100%', pr: '64px' }
                    : { maxWidth: 1000, mx: 'auto', width: '100%' })),
                }}>
                  <Editor
                    content={activeTab.content}
                    onChange={onContentChange}
                    darkMode={isDarkTheme(theme as ThemeName)}
                    theme={theme}
                    filePath={activeTab.filePath}
                    onStatusChange={onStatusChange}
                    zoomLevel={currentZoom}
                    focusRequestId={focusRequestId}
                    revealLineRequest={revealLineRequest.requestId > revealedId ? revealLineRequest : undefined}
                      onLineRevealed={setRevealedId}
                    fontSize={editorSettings?.fontSize}
                    fontFamily={editorSettings?.fontFamily}
                    showLineNumbers={editorSettings?.showLineNumbers}
                    tabSize={editorSettings?.tabSize}
                    wordWrap={editorSettings?.wordWrap}
                    minimap={editorSettings?.minimap}
                    showFormattingBar={editorSettings?.showFormattingBar}
                    showWhitespace={editorSettings?.showWhitespace}
                    tableConversion={editorSettings?.tableConversion}
                    onSnackbar={onSnackbar}
                    onTableConversionSettingChange={onTableConversionSettingChange}
                    tabs={tabs}
                    activeTabId={activeTabId}
                    onTabSwitch={onTabChange}
                    fileNotFound={
                      activeTab.isNew && activeTab.filePath
                        ? {
                            filePath: activeTab.filePath,
                            onClose: () => onTabClose(activeTab.id),
                          }
                        : undefined
                    }
                  />
                </Box>
              )}
              {effectiveViewMode === 'preview' && fileKind === 'html' && (
                <Box sx={{ flex: 1, minWidth: 0, overflow: 'hidden' }}>
                  <HtmlPreview key={`${activeTab.id}-${fileRevision}`} revision={fileRevision} content={activeTab.content} filePath={activeTab.filePath} zoomLevel={currentZoom} />
                </Box>
              )}
              {fileKind === 'image' && activeTab.filePath && (
                <Box sx={{ flex: 1, minWidth: 0, overflow: 'hidden' }}>
                  <ImageView
                    filePath={activeTab.filePath}
                    version={`${activeTab.fileHashInfo?.hash}-${activeTab.fileHashInfo?.modified_time}-${fileRevision}`}
                    zoomLevel={currentZoom}
                  />
                </Box>
              )}
              {effectiveViewMode === 'preview' && fileKind !== 'html' && fileKind !== 'image' && (
                <Box sx={{ flex: 1, minWidth: 0, overflow: 'hidden' }}>
                  <Preview
                    revision={fileRevision}
                    content={activeTab.content}
                    darkMode={isDarkTheme(theme as ThemeName)}
                    theme={theme}
                    globalVariables={globalVariables}
                    zoomLevel={currentZoom}
                    onContentChange={onContentChange}
                    filePath={activeTab.filePath}
                    renderingSettings={renderingSettings}
                    previewSettings={previewSettings}
                    direction={previewDirection}
                    onDirectionChange={onPreviewDirectionChange}
                    scrollFraction={scrollState.source !== 'preview' ? scrollState.fraction : undefined}
                    onScrollChange={handlePreviewScrollChange}
                    revealHeadingRequest={revealLineRequest.requestId > 0 ? { index: revealLineRequest.headingIndex, requestId: revealLineRequest.requestId } : undefined}
                    viewMode="preview"
                    onOpenSettings={onOpenSettings}
                  />
                </Box>
              )}

              {/* Takes no room, so that it is in the corner of the file and not of the outline */}
              {zoomControl && !rinActive && (
                <Box sx={{ position: 'relative', width: 0, flexShrink: 0 }}><ZoomControl {...zoomControl} /></Box>
              )}

              {/* Persistent outline panel */}
              {showPersistentOutline && (
                <OutlinePanel
                  headings={headings}
                  onHeadingClick={handleHeadingClick}
                />
              )}

              {/* Overlay outline drawer */}
              {showOverlayOutline && (
                <Drawer
                  anchor="right"
                  variant="temporary"
                  open={outlinePanelOpen}
                  onClose={onOutlinePanelClose}
                  PaperProps={{ sx: { width: DRAWER_WIDTH_PX } }}
                >
                  <OutlinePanel
                    headings={headings}
                    onHeadingClick={handleHeadingClick}
                    onClose={onOutlinePanelClose}
                    width={DRAWER_WIDTH_PX}
                  />
                </Drawer>
              )}
            </>
          )}
        </Box>
      </Box>
        <TerminalPanel hidden={rinActive} headerSlot={terminalSlot} />
      </Box>

      {/* Overlay folder tree drawer */}
      {showOverlayFolderTree && (
        <Drawer
          anchor="left"
          variant="temporary"
          open={folderTreePanelOpen}
          onClose={onFolderTreePanelClose}
          PaperProps={{ sx: { width: DRAWER_WIDTH_PX } }}
        >
          <TitleBarSpace />
          <Box sx={{ flex: 1, minHeight: 0 }}>
            <FolderTreePanel
              rootFolderName={folderTreeRootFolderName}
              tree={folderTree}
              isLoading={folderTreeIsLoading}
              activeFilePath={activeTab?.filePath}
              onFileClick={(filePath) => {
                openFromTree(filePath);
                onFolderTreePanelClose();
              }}
              onToggleExpand={onFolderTreeToggleExpand}
              onOpenFolder={onFolderTreeOpenFolder}
              onCloseFolder={onFolderTreeCloseFolder}
              onRefresh={onFolderTreeRefresh}
              rootPath={folderTreeRootPath}
              onToggleAll={onFolderTreeToggleAll}
              onSearchText={() => setTextSearchOpen(true)}
              onCreate={onFolderTreeCreate}
              onClose={onFolderTreePanelClose}
              width={DRAWER_WIDTH_PX}
              onRenameRequest={onRenameRequest}
              onRevealRequest={onRevealRequest}
              onCopyPaths={onCopyPaths}
              onDeleteRequest={onDeleteRequest}
              onMovePaths={onMovePaths}
            />
          </Box>
        </Drawer>
      )}
    </Box>
  );
};

export default AppContent;
