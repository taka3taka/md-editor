import { desktopApi } from '../api/desktopApi';
import { loadFailedKey } from '../utils/fileTypes';
import { baseName, isSameOrInside, joinPath, movablePaths } from '../utils/folderTreeUtils';
import { storeApi } from '../api/storeApi';
import { useState, useEffect, useCallback, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useTabsDesktop } from './useTabsDesktop';
import { useZoom } from './useZoom';
import { ZOOM_CONFIG } from '../constants/zoom';
import { Tab } from '../types/tab';
import { SettingsFocusTarget } from '../types/settingsFocus';
import { useEditorFocus } from './useEditorFocus';
import { useFolderTree } from './useFolderTree';
import { rotateViewMode as rotateViewModeUtil } from '../utils/viewModeUtils';
import { botStore } from '../utils/botStore';
import { normalizeFilePath } from '../utils/pathUtils';
import { terminalStore } from '../utils/terminalStore';
import { revealInFileManager } from '../utils/revealInFileManager';

// Extracted sub-hooks
import { useSettings } from './useSettings';
import { useFileChangeDetection } from './useFileChangeDetection';
import { useFileOperations } from './useFileOperations';
import { useAutoSave } from './useAutoSave';
import { useUpdateChecker } from './useUpdateChecker';
import { useKeyboardShortcuts } from './useKeyboardShortcuts';
import { useEasterEggs } from './useEasterEggs';
import { useWhatsNew } from './useWhatsNew';
import { useMilestone } from './useMilestone';
import { useStarPrompt } from './useStarPrompt';

/** How long the transient "Saved" status message stays visible in the status bar. */
const SAVE_STATUS_DISPLAY_MS = 3000;

/** Delay before requesting editor focus after switching into a mode that shows the editor.
 * Gives Monaco time to finish mounting/layout before receiving focus. */
const EDITOR_FOCUS_DELAY_MS = 100;

export const useAppState = () => {
  const { t } = useTranslation();

  // UI state (owned by orchestrator)
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsFocusTarget, setSettingsFocusTarget] = useState<SettingsFocusTarget | null>(null);
  const [helpOpen, setHelpOpen] = useState(false);
  const [recentFilesOpen, setRecentFilesOpen] = useState(false);
  const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' | 'warning' }>({
    open: false,
    message: '',
    severity: 'success'
  });
  const [saveStatusMessage, setSaveStatusMessage] = useState<string | null>(null);
  const saveStatusTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const showSaveStatus = useCallback((message: string) => {
    if (saveStatusTimerRef.current) {
      clearTimeout(saveStatusTimerRef.current);
    }
    setSaveStatusMessage(message);
    saveStatusTimerRef.current = setTimeout(() => {
      setSaveStatusMessage(null);
    }, SAVE_STATUS_DISPLAY_MS);
  }, []);
  const [editorStatus, setEditorStatus] = useState({
    line: 1,
    column: 1,
    totalCharacters: 0,
    selectedCharacters: 0,
    totalWords: 0,
    selectedWords: 0
  });
  // The preview and the outline start hidden every time; they are shown when asked for
  const [viewMode, setViewMode] = useState<'split' | 'editor' | 'preview'>('editor');
  const [outlinePanelOpen, setOutlinePanelOpen] = useState(false);
  const [folderTreePanelOpen, setFolderTreePanelOpen] = useState(false);

  // Reopen the folder panel as it was when the app was closed
  const folderPanelRestoredRef = useRef(false);
  useEffect(() => {
    void (async () => {
      const view = await storeApi.loadFolderTreeView?.();
      if (view?.open) setFolderTreePanelOpen(true);
      folderPanelRestoredRef.current = true;
    })();
  }, []);
  useEffect(() => {
    if (folderPanelRestoredRef.current) {
      void storeApi.saveFolderTreeView?.({ open: folderTreePanelOpen });
    }
  }, [folderTreePanelOpen]);

  // 臨 (Rin) focus mode — session-only (never persisted). Hides all chrome and
  // shows only the current file's editor. Forces Editor view-mode while active
  // and restores the previous view-mode on exit.
  const [rinActive, setRinActive] = useState(false);
  const prevViewModeRef = useRef<'split' | 'editor' | 'preview'>('editor');

  // Tab management
  const {
    tabs,
    activeTabId,
    activeTab,
    isInitialized,
    removeTab,
    toggleTabPinned,
    removeTabs,
    setActiveTab,
    updateTabContent,
    reloadTabContent,
    updateTabFileHash,
    setTabModified,
    reorderTabs,
    openFile,
    saveTab,
    saveTabAs,
    createNewTab,
    renameFile,
    followMove,
    updateTabTitle,
  } = useTabsDesktop();

  // Zoom management
  const {
    currentZoom,
    zoomPercentage,
    isAtLimit,
    setZoom,
    zoomIn,
    zoomOut,
    resetZoom,
    canZoomIn,
    canZoomOut,
  } = useZoom(ZOOM_CONFIG);

  // Editor focus management
  const { focusRequestId, requestEditorFocus } = useEditorFocus();

  // Settings management
  const {
    theme,
    language,
    tabLayout,
    setTabLayout,
    tabSidebarPinned,
    toggleTabSidebarPinned,
    tabSidebarWidth,
    setTabSidebarWidth,
    globalVariables,
    setGlobalVariables,
    customThemes,
    handleCustomThemesChange,
    appSettings,
    isSettingsLoaded,
    currentTheme,
    handleLanguageChange,
    handleThemeChange,
    handleAppSettingsChange,
  } = useSettings({
    isInitialized,
    currentZoom,
    zoomIn,
    zoomOut,
  });

  // Easter eggs
  const {
    as400Unlocked,
    showUnlockAnimation,
    isLateNight,
  } = useEasterEggs(isInitialized, handleThemeChange);

  // Folder tree management
  const {
    rootPath: folderTreeRootPath,
    rootFolderName: folderTreeRootFolderName,
    tree: folderTree,
    isLoading: folderTreeIsLoading,
    openFolder: folderTreeOpenFolder,
    openFolderAt: folderTreeOpenFolderAt,
    closeFolder: folderTreeCloseFolder,
    toggleExpand: folderTreeToggleExpand,
    refreshTree: folderTreeRefreshTree,
    toggleAll: folderTreeToggleAll,
    createEntry: folderTreeCreateEntry,
    reloadQuietly: folderTreeReload,
    revealPath: folderTreeReveal,
  } = useFolderTree(appSettings.interface.folderTreeFileFilter === 'all');

  // File change detection
  const {
    fileChangeDialog,
    setFileChangeDialog,
    refreshFile,
    revision: fileRevision,
  } = useFileChangeDetection({
    tabs,
    activeTab,
    isInitialized,
    reloadTabContent,
    updateTabFileHash,
    setTabModified,
    setActiveTab,
  });

  // GitHub star prompt: counts manual saves and shows a small card after one
  // once the user has clearly been using the app (see utils/starPrompt.ts).
  const {
    starPromptVisible,
    starPromptShowNever,
    notifyManualSave,
    handleStarPromptStar,
    handleStarPromptLater,
    handleStarPromptNever,
  } = useStarPrompt({ isInitialized, isSettingsLoaded, blocked: true /* スター依頼は出さない */ });

  // File operations
  const {
    saveBeforeCloseDialog,
    setSaveBeforeCloseDialog,
    isDragOver,
    setIsDragOver,
    handleOpenFile,
    handleSaveFile,
    handleSaveFileAs,
    handleSaveWithVariables,
    handleTabClose,
    handleSaveBeforeClose,
    handleDontSaveBeforeClose,
    handleCancelBeforeClose,
    startCloseQueue,
  } = useFileOperations({
    onManualSave: notifyManualSave,
    activeTab,
    tabs,
    globalVariables,
    openFile,
    saveTab,
    saveTabAs,
    removeTab,
    requestEditorFocus,
    setSnackbar,
    showSaveStatus,
    t,
  });

  // Auto-save
  useAutoSave({
    activeTab,
    appSettings,
    isSettingsLoaded,
    isInitialized,
    saveTab,
    showSaveStatus,
    t,
  });

  // Update checker
  const {
    updateDialogOpen,
    updateDialogPhase,
    updateInfo,
    updateDownloadProgress,
    handleCheckForUpdate,
    handleDismissUpdate,
  } = useUpdateChecker({
    isInitialized,
    isSettingsLoaded,
    setSnackbar,
    t,
  });

  // Milestone / thank-you greeting (shown once before What's New)
  const {
    milestoneOpen,
    milestonePending,
    handleMilestoneClose,
  } = useMilestone(false, false) /* 記念ダイアログと What's New の自動表示を止める */;

  // What's New dialog (waits behind a pending milestone greeting)
  const {
    whatsNewOpen,
    handleWhatsNewOpen,
    handleWhatsNewClose,
  } = useWhatsNew(isInitialized, isSettingsLoaded, milestonePending);

  // Simple handlers
  const handleContentChange = (content: string) => {
    if (activeTab) {
      updateTabContent(activeTab.id, content);
    }
  };

  const handleSettingsOpen = (target?: SettingsFocusTarget) => {
    setSettingsFocusTarget(target ?? null);
    setSettingsOpen(true);
  };
  const handleSettingsClose = () => {
    setSettingsOpen(false);
    setSettingsFocusTarget(null);
  };
  const handleHelpOpen = () => setHelpOpen(true);
  const handleHelpClose = () => setHelpOpen(false);

  const handleRecentFilesOpen = () => setRecentFilesOpen(true);
  const handleRecentFilesClose = () => setRecentFilesOpen(false);

  const handleRecentFileSelect = async (filePath: string) => {
    try {
      await openFile(filePath);
      requestEditorFocus();
    } catch (error) {
      console.error('Failed to open recent file:', error);
      setSnackbar({ open: true, message: t(loadFailedKey(error)), severity: 'error' });
    }
  };

  // Rename dialog state
  const [renameDialog, setRenameDialog] = useState<{ open: boolean; filePath: string; currentName: string; tabId?: string }>({
    open: false, filePath: '', currentName: '',
  });

  const handleRenameRequest = useCallback((filePath: string) => {
    const name = filePath.substring(filePath.lastIndexOf('/') + 1);
    setRenameDialog({ open: true, filePath, currentName: name });
  }, []);

  const handleRenameConfirm = useCallback(async (newName: string) => {
    try {
      if (renameDialog.tabId && !renameDialog.filePath) {
        // Unsaved tab: only update title
        updateTabTitle(renameDialog.tabId, newName);
      } else {
        // Saved file (from tab or folder tree): rename on filesystem
        await renameFile(renameDialog.filePath, newName);
        folderTreeRefreshTree();
      }
      setRenameDialog({ open: false, filePath: '', currentName: '' });
      setSnackbar({ open: true, message: t('folderTree.renameSuccess'), severity: 'success' });
    } catch (error) {
      console.error('Failed to rename file:', error);
      const msg = error instanceof Error ? error.message : t('folderTree.renameFailed');
      setSnackbar({ open: true, message: msg, severity: 'error' });
    }
  }, [renameFile, renameDialog.filePath, renameDialog.tabId, updateTabTitle, folderTreeRefreshTree, t]);

  const handleRenameCancel = useCallback(() => {
    setRenameDialog({ open: false, filePath: '', currentName: '' });
  }, []);

  const handleTabRenameRequest = useCallback((tabId: string) => {
    const tab = tabs.find(t => t.id === tabId);
    if (!tab) return;
    const currentName = tab.filePath
      ? tab.filePath.substring(tab.filePath.lastIndexOf('/') + 1)
      : tab.title;
    setRenameDialog({ open: true, filePath: tab.filePath || '', currentName, tabId });
  }, [tabs]);

  // Tab context menu handlers
  const handleToggleTabPinned = useCallback((tabId: string) => {
    toggleTabPinned(tabId);
  }, [toggleTabPinned]);

  const handleCopyFilePath = useCallback(async (tabId: string) => {
    const tab = tabs.find(t => t.id === tabId);
    if (!tab?.filePath) return;
    try {
      await navigator.clipboard.writeText(tab.filePath);
      setSnackbar({ open: true, message: t('tabs.pathCopied'), severity: 'success' });
    } catch {
      setSnackbar({ open: true, message: t('tabs.copyFailed'), severity: 'error' });
    }
  }, [tabs, t]);

  const handleCopyPaths = useCallback(async (paths: string[]) => {
    try {
      await navigator.clipboard.writeText(paths.join('\n'));
      setSnackbar({ open: true, message: t('tabs.pathCopied'), severity: 'success' });
    } catch {
      setSnackbar({ open: true, message: t('tabs.copyFailed'), severity: 'error' });
    }
  }, [t]);

  // Files and folders waiting for the user to confirm their removal
  const [deleteRequest, setDeleteRequest] = useState<string[]>([]);
  const tabsInside = useCallback(
    (paths: string[]) => tabs.filter(tab => tab.filePath && paths.some(path => isSameOrInside(tab.filePath!, path))),
    [tabs],
  );

  const handleDeleteConfirm = useCallback(async () => {
    const paths = deleteRequest;
    setDeleteRequest([]);
    const removed: string[] = [];
    for (const path of paths) {
      try {
        await desktopApi.trashPath(path);
        removed.push(path);
      } catch (error) {
        console.error('Failed to move to the trash:', error);
      }
    }
    const tabIds = tabsInside(removed).map(tab => tab.id);
    if (tabIds.length > 0) removeTabs(tabIds);
    await folderTreeReload();
    const ok = removed.length === paths.length;
    setSnackbar({ open: true, message: t(ok ? 'folderTree.deleteSuccess' : 'folderTree.deleteFailed'), severity: ok ? 'success' : 'error' });
  }, [deleteRequest, tabsInside, removeTabs, folderTreeReload, t]);

  const handleMovePaths = useCallback(async (paths: string[], targetDir: string) => {
    const moves: { from: string; to: string }[] = [];
    let failure = '';
    for (const from of movablePaths(paths, targetDir)) {
      const to = joinPath(targetDir, baseName(from));
      const result = await desktopApi.renameFile(from, to);
      if (result.success) {
        moves.push({ from, to });
        followMove(from, to);
      } else {
        failure = t(result.error?.includes('already exists') ? 'folderTree.moveErrorExists' : 'folderTree.moveFailed', { name: baseName(from) });
      }
    }
    if (moves.length > 0) await folderTreeReload(moves);
    if (failure) setSnackbar({ open: true, message: failure, severity: 'error' });
    else if (moves.length > 0) setSnackbar({ open: true, message: t('folderTree.moveSuccess', { folder: baseName(targetDir) }), severity: 'success' });
  }, [followMove, folderTreeReload, t]);

  const handleRevealInFileManager = useCallback(async (filePath: string) => {
    try {
      await revealInFileManager(filePath);
    } catch {
      setSnackbar({ open: true, message: t('tabs.revealFailed'), severity: 'error' });
    }
  }, [t]);

  const handleTabRevealInFileManager = useCallback((tabId: string) => {
    const tab = tabs.find(t => t.id === tabId);
    if (!tab?.filePath || tab.isNew) return;
    handleRevealInFileManager(tab.filePath);
  }, [tabs, handleRevealInFileManager]);

  const handleCopyFileName = useCallback(async (tabId: string) => {
    const tab = tabs.find(t => t.id === tabId);
    if (!tab) return;
    const fileName = tab.filePath
      ? tab.filePath.substring(tab.filePath.lastIndexOf('/') + 1)
      : tab.title;
    try {
      await navigator.clipboard.writeText(fileName);
      setSnackbar({ open: true, message: t('tabs.fileNameCopied'), severity: 'success' });
    } catch {
      setSnackbar({ open: true, message: t('tabs.copyFailed'), severity: 'error' });
    }
  }, [tabs, t]);

  const handleCloseOtherTabs = useCallback((tabId: string) => {
    const targets = tabs.filter(tab => tab.id !== tabId && !tab.isPinned);
    const cleanIds = targets.filter(tab => !tab.isModified).map(tab => tab.id);
    const dirtyIds = targets.filter(tab => tab.isModified).map(tab => tab.id);
    if (cleanIds.length > 0) {
      removeTabs(cleanIds);
    }
    if (dirtyIds.length > 0) {
      startCloseQueue(dirtyIds);
    }
  }, [tabs, removeTabs, startCloseQueue]);

  const handleCloseTabsToRight = useCallback((tabId: string) => {
    const tabIndex = tabs.findIndex(t => t.id === tabId);
    if (tabIndex === -1) return;
    const targets = tabs.slice(tabIndex + 1).filter(tab => !tab.isPinned);
    const cleanIds = targets.filter(tab => !tab.isModified).map(tab => tab.id);
    const dirtyIds = targets.filter(tab => tab.isModified).map(tab => tab.id);
    if (cleanIds.length > 0) {
      removeTabs(cleanIds);
    }
    if (dirtyIds.length > 0) {
      startCloseQueue(dirtyIds);
    }
  }, [tabs, removeTabs, startCloseQueue]);

  const handleCloseAllTabs = useCallback(() => {
    const targets = tabs.filter(tab => !tab.isPinned);
    const cleanIds = targets.filter(tab => !tab.isModified).map(tab => tab.id);
    const dirtyIds = targets.filter(tab => tab.isModified).map(tab => tab.id);
    if (cleanIds.length > 0) {
      removeTabs(cleanIds);
    }
    if (dirtyIds.length > 0) {
      startCloseQueue(dirtyIds);
    }
  }, [tabs, removeTabs, startCloseQueue]);

  const handleCloseSavedTabs = useCallback(() => {
    const savedIds = tabs.filter(tab => !tab.isPinned && !tab.isModified).map(tab => tab.id);
    if (savedIds.length > 0) {
      removeTabs(savedIds);
    }
  }, [tabs, removeTabs]);

  const handleFolderTreeFileClick = useCallback(async (filePath: string) => {
    try {
      await openFile(filePath);
      requestEditorFocus();
    } catch (error) {
      console.error('Failed to open file from folder tree:', error);
      setSnackbar({ open: true, message: t(loadFailedKey(error)), severity: 'error' });
    }
  }, [openFile, requestEditorFocus, t]);

  const showFolder = useCallback((selected: string | null) => {
    if (selected) {
      setFolderTreePanelOpen(true);
      if (appSettings.interface.folderTreeDisplayMode === 'off') {
        const updatedSettings = {
          ...appSettings,
          interface: {
            ...appSettings.interface,
            folderTreeDisplayMode: 'persistent' as const,
          },
        };
        handleAppSettingsChange(updatedSettings);
      }
    }
  }, [appSettings, handleAppSettingsChange]);

  const handleOpenFolder = useCallback(async () => showFolder(await folderTreeOpenFolder()), [folderTreeOpenFolder, showFolder]);
  const handleOpenFolderAt = useCallback(async (path: string) => showFolder(await folderTreeOpenFolderAt(path)), [folderTreeOpenFolderAt, showFolder]);

  const handleCloseSnackbar = () => setSnackbar({ ...snackbar, open: false });

  const handleTabChange = (tabId: string) => {
    setActiveTab(tabId);
    requestEditorFocus();
  };

  const handleNewTab = () => {
    createNewTab();
    requestEditorFocus();
  };

  const handleTabReorder = (reorderedTabs: Tab[]) => {
    reorderTabs(reorderedTabs);
  };

  // Outline panel toggle (header button + Ctrl+Shift+O).
  // The outline setting persists as one of persistent / overlay / off
  // (off = `outlineEnabled` false). The button is a single entry point:
  //   - off            → restore to the remembered style and show
  //   - on, persistent → turn off (persisted; the only way to hide the docked panel)
  //   - on, overlay    → open/close the transient drawer (off stays in Settings)
  const handleOutlineToggle = useCallback(() => {
    if (!appSettings.interface.outlineEnabled) {
      handleAppSettingsChange({
        ...appSettings,
        interface: { ...appSettings.interface, outlineEnabled: true },
      });
      setOutlinePanelOpen(true);
      return;
    }
    setOutlinePanelOpen((prev) => !prev);
  }, [appSettings, handleAppSettingsChange]);

  // View mode
  // A script asks to show a file: preview it and point it out in the folder tree.
  // The keyboard stays where it is, as the user may be typing in the terminal.
  const showFile = useCallback(async (filePath: string) => {
    try {
      // An open tab takes the new content without asking, unless it was edited
      const shown = tabs.find((tab) => tab.filePath === normalizeFilePath(filePath));
      if (shown && !shown.isModified) {
        const file = await desktopApi.readFileByPath(filePath);
        if (file.error) throw new Error(file.error);
        const hash = await desktopApi.getFileHash(filePath);
        if (file.content !== shown.content) reloadTabContent(shown.id, file.content);
        updateTabFileHash(shown.id, hash);
      }
      await openFile(filePath);
      botStore.select(null);
      terminalStore.setViewerHidden(false);
      if (!rinActive) setViewMode('preview');
      await folderTreeReveal(filePath);
    } catch (error) {
      console.error('Failed to show file:', error);
      setSnackbar({ open: true, message: t(loadFailedKey(error)), severity: 'error' });
    }
  }, [tabs, openFile, reloadTabContent, updateTabFileHash, rinActive, folderTreeReveal, t]);

  const handleRefreshFile = useCallback(async () => {
    try {
      await refreshFile();
    } catch (error) {
      console.error('Failed to refresh file:', error);
      setSnackbar({ open: true, message: t(loadFailedKey(error)), severity: 'error' });
    }
  }, [refreshFile, t]);

  const rotateViewMode = useCallback(() => {
    setViewMode(rotateViewModeUtil(viewMode));
  }, [viewMode]);

  const changeViewMode = useCallback((mode: 'split' | 'editor' | 'preview') => {
    setViewMode(mode);
  }, []);

  // 臨 (Rin) focus mode toggle. Enter: snapshot current view-mode, force Editor.
  // Exit: restore the snapshot. Session-only — not persisted.
  const enterRin = useCallback(() => {
    setRinActive((active) => {
      if (active) return true;
      prevViewModeRef.current = viewMode;
      setViewMode('editor');
      return true;
    });
  }, [viewMode]);

  const exitRin = useCallback(() => {
    setRinActive((active) => {
      if (!active) return false;
      setViewMode(prevViewModeRef.current);
      return false;
    });
  }, []);

  const toggleRin = useCallback(() => {
    if (rinActive) {
      exitRin();
    } else {
      enterRin();
    }
  }, [rinActive, enterRin, exitRin]);

  // Focus editor when switching to a mode that shows the editor
  const startedRef = useRef(false);
  useEffect(() => {
    if (!isSettingsLoaded) return;
    const isStart = !startedRef.current;
    startedRef.current = true;
    // The terminals that came back get the keyboard at the start
    if (isStart && terminalStore.get().visible) return;
    if (viewMode === 'split' || viewMode === 'editor') {
      const timer = setTimeout(() => {
        requestEditorFocus();
      }, EDITOR_FOCUS_DELAY_MS);
      return () => clearTimeout(timer);
    }
  }, [viewMode, isSettingsLoaded, requestEditorFocus]);

  // Note: No auto-creation of tabs when empty.
  // The EmptyState component is shown instead (see AppContent).

  // Keyboard shortcuts
  const { handleKeyDown } = useKeyboardShortcuts({
    onNewTab: handleNewTab,
    onOpenFile: handleOpenFile,
    onSaveFile: handleSaveFile,
    onSaveFileAs: handleSaveFileAs,
    onRecentFilesOpen: handleRecentFilesOpen,
    onHelpOpen: handleHelpOpen,
    onSettingsOpen: handleSettingsOpen,
    onRotateViewMode: rotateViewMode,
    onChangeViewMode: changeViewMode,
    tabs,
    activeTabId,
    setActiveTab,
    appSettings,
    onToggleOutline: handleOutlineToggle,
    setFolderTreePanelOpen,
  });

  return {
    // State
    theme,
    customThemes,
    handleCustomThemesChange,
    settingsOpen,
    settingsFocusTarget,
    helpOpen,
    recentFilesOpen,
    snackbar,
    globalVariables,
    language,
    tabLayout,
    tabSidebarPinned,
    toggleTabSidebarPinned,
    tabSidebarWidth,
    setTabSidebarWidth,
    viewMode,
    rinActive,
    toggleRin,
    exitRin,
    isSettingsLoaded,
    editorStatus,
    fileChangeDialog,
    saveBeforeCloseDialog,
    isDragOver,
    tabs,
    activeTabId,
    activeTab,
    isInitialized,
    currentTheme,
    currentZoom,
    zoomPercentage,
    isAtLimit,
    canZoomIn,
    canZoomOut,

    // Save status (for status bar)
    saveStatusMessage,

    // Outline panel
    outlinePanelOpen,
    handleOutlineToggle,

    // Folder tree
    folderTreePanelOpen,
    folderTreeRootPath,
    folderTreeRootFolderName,
    folderTree,
    folderTreeIsLoading,

    // New unified settings
    appSettings,

    // Easter eggs
    as400Unlocked,
    showUnlockAnimation,
    isLateNight,

    // Milestone greeting state
    milestoneOpen,
    handleMilestoneClose,

    // What's New state
    whatsNewOpen,

    // GitHub star prompt card
    starPromptVisible,
    starPromptShowNever,
    handleStarPromptStar,
    handleStarPromptLater,
    handleStarPromptNever,

    // Update state
    updateDialogOpen,
    updateDialogPhase,
    updateInfo,
    updateDownloadProgress,

    // Editor focus
    focusRequestId,
    requestEditorFocus,

    // Handlers
    handleContentChange,
    handleSettingsOpen,
    handleSettingsClose,
    handleHelpOpen,
    handleHelpClose,
    handleRecentFileSelect,
    handleRecentFilesOpen,
    handleRecentFilesClose,
    handleLanguageChange,
    handleThemeChange,
    handleAppSettingsChange,
    handleCloseSnackbar,
    handleOpenFile,
    showFile,
    handleRefreshFile,
    fileRevision,
    handleSaveFile,
    handleSaveFileAs,
    handleSaveWithVariables,
    handleTabChange,
    handleTabClose,
    handleNewTab,
    handleSaveBeforeClose,
    handleDontSaveBeforeClose,
    handleCancelBeforeClose,
    handleTabReorder,
    handleCheckForUpdate,
    handleDismissUpdate,
    handleWhatsNewOpen,
    handleWhatsNewClose,
    handleKeyDown,
    handleFolderTreeFileClick,
    handleOpenFolder,
    handleOpenFolderAt,

    // Tab handlers
    removeTab,
    setActiveTab,
    updateTabContent,
    updateTabFileHash,
    reorderTabs,
    openFile,
    saveTab,
    saveTabAs,
    createNewTab,

    // Zoom handlers
    setZoom,
    zoomIn,
    zoomOut,
    resetZoom,

    // Setters
    setSnackbar,
    setEditorStatus,
    setFileChangeDialog,
    setSaveBeforeCloseDialog,
    setIsDragOver,
    setOutlinePanelOpen,
    setFolderTreePanelOpen,
    folderTreeCloseFolder,
    folderTreeToggleExpand,
    folderTreeRefreshTree,
    folderTreeToggleAll,
    folderTreeCreateEntry,
    deleteRequest,
    deleteClosesUnsaved: tabsInside(deleteRequest).some(tab => tab.isModified),
    setDeleteRequest,
    handleDeleteConfirm,
    handleMovePaths,
    renameDialog,
    handleRenameRequest,
    handleRenameConfirm,
    handleRenameCancel,
    handleTabRenameRequest,
    handleToggleTabPinned,
    handleCopyFilePath,
    handleCopyFileName,
    handleRevealInFileManager,
    handleCopyPaths,
    handleTabRevealInFileManager,
    handleCloseOtherTabs,
    handleCloseTabsToRight,
    handleCloseAllTabs,
    handleCloseSavedTabs,
    setGlobalVariables,
    setTabLayout,
    setViewMode,

    // Translation
    t,

    // Constants
    ZOOM_CONFIG,
  };
};
