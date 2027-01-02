import { act, render, screen, fireEvent, waitFor } from '@testing-library/react';
import { vi, afterEach, describe, it, expect, beforeEach } from 'vitest';

vi.mock('../../api/storeApi', () => ({
  storeApi: {
    loadRecentFiles: vi.fn().mockResolvedValue([]),
  },
}));

const system = vi.hoisted(() => ({ platform: 'windows', fullscreen: false, resized: () => {} }));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    isFullscreen: () => Promise.resolve(system.fullscreen),
    onResized: (listener: () => void) => { system.resized = listener; return Promise.resolve(() => {}); },
  }),
}));

vi.mock('../../utils/platform', () => ({
  getPlatform: () => system.platform,
  formatKeyboardShortcut: (key: string, withShift?: boolean) =>
    withShift ? `Ctrl+Shift+${key}` : `Ctrl+${key}`,
}));

import { onSearchRequest } from '../../utils/editorSearch';
import AppHeader from '../AppHeader';
import { storeApi } from '../../api/storeApi';
import { terminalStore } from '../../utils/terminalStore';
import type { Tab } from '../../types/tab';
import type { FolderTreeDisplayMode } from '../../types/folderTree';

describe('AppHeader', () => {
  const createDefaultProps = () => ({
    viewMode: 'split' as const,
    tabs: [{ id: '1', title: 'a.md', content: '', isModified: false, isNew: false }] as Tab[],
    activeTab: { id: '1', title: 'test.md', content: '', isModified: false, isNew: false } as Tab | null,
    outlineActive: false,
    folderTreePanelOpen: false,
    folderTreeDisplayMode: 'persistent' as FolderTreeDisplayMode,
    rinActive: false,
    onViewModeChange: vi.fn(),
    onRinToggle: vi.fn(),
    onCloseAllTabs: vi.fn(),
    onCloseSavedTabs: vi.fn(),
    onNewTab: vi.fn(),
    onOpenFile: vi.fn(),
    onOpenFolder: vi.fn(),
    onSaveFile: vi.fn(),
    onSaveFileAs: vi.fn(),
    onSaveWithVariables: vi.fn(),
    onRecentFileSelect: vi.fn(),
    onOutlineToggle: vi.fn(),
    onFolderTreeToggle: vi.fn(),
    t: (key: string) => key,
  });

  let props: ReturnType<typeof createDefaultProps>;

  beforeEach(() => {
    props = createDefaultProps();
    vi.mocked(storeApi.loadRecentFiles).mockResolvedValue([]);
  });

  // T-AH-01: the name is already in the window title, so the header leaves it out
  it('T-AH-01: does not repeat the app title', () => {
    render(<AppHeader {...props} />);
    expect(screen.queryByText('app.title')).not.toBeInTheDocument();
  });

  it('doubles as the title bar on macOS, except in full screen', async () => {
    system.platform = 'mac';
    render(<AppHeader {...props} />);
    const toolbar = screen.getByText('app.title').closest<HTMLElement>('.MuiToolbar-root')!;
    expect(toolbar).toHaveAttribute('data-tauri-drag-region');
    await waitFor(() => expect(toolbar).toHaveStyle({ paddingLeft: '82px' }));
    system.fullscreen = true;
    act(() => system.resized());
    await waitFor(() => expect(screen.queryByText('app.title')).not.toBeInTheDocument());
    expect(toolbar).not.toHaveStyle({ paddingLeft: '82px' });
    Object.assign(system, { platform: 'windows', fullscreen: false });
  });

  it('opens the launch settings of the chosen agent', () => {
    terminalStore.reset();
    render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('claude.choose'));
    fireEvent.click(screen.getByText('Codex'));
    expect(terminalStore.get().agentDialog?.kind).toBe('codex');
    terminalStore.reset();
  });

  // T-AH-02: renders view mode toggle buttons
  it('T-AH-02: renders view mode toggle buttons', () => {
    render(<AppHeader {...props} />);
    expect(screen.getByLabelText('buttons.splitView')).toBeInTheDocument();
    expect(screen.getByLabelText('buttons.editorOnly')).toBeInTheDocument();
    expect(screen.getByLabelText('buttons.previewOnly')).toBeInTheDocument();
  });

  // T-AH-04: file menu shows menu items when anchor is set
  it('T-AH-04: renders file menu items from the button above the file view', async () => {

    render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('tabs.moreActions'));

    await waitFor(() => {
      expect(screen.getByText('buttons.newFile')).toBeInTheDocument();
      expect(screen.getByText('buttons.openFile')).toBeInTheDocument();
      expect(screen.getByText('buttons.save')).toBeInTheDocument();
      expect(screen.getByText('buttons.saveAs')).toBeInTheDocument();
    });
  });

  // T-AH-05: new file menu item calls onNewTab
  it('T-AH-05: calls onNewTab when New File is clicked', async () => {

    render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('tabs.moreActions'));

    await waitFor(() => {
      expect(screen.getByText('buttons.newFile')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByText('buttons.newFile'));
    expect(props.onNewTab).toHaveBeenCalledTimes(1);
  });

  // T-AH-06: loads recent files when menu opens
  it('T-AH-06: loads recent files when menu opens', async () => {
    const recentFiles = [
      { id: 'r1', filePath: '/test.md', fileName: 'test.md', lastOpened: 1000, openCount: 1 },
    ];
    vi.mocked(storeApi.loadRecentFiles).mockResolvedValue(recentFiles);


    render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('tabs.moreActions'));

    await waitFor(() => {
      expect(screen.getByText('test.md')).toBeInTheDocument();
    });
  });

  // T-AH-07: outline toggle button calls onOutlineToggle
  it('T-AH-07: calls onOutlineToggle when outline button clicked', () => {
    render(<AppHeader {...props} />);
    // Locate the outline button via its icon's test id (no aria-label on the button)
    const outlineBtn = screen.getByTestId('TocOutlinedIcon').closest('button');
    expect(outlineBtn).not.toBeNull();
    fireEvent.click(outlineBtn!);
    expect(props.onOutlineToggle).toHaveBeenCalledTimes(1);
  });

  it('opens the search only where there is an editor to search in', () => {
    const listener = vi.fn();
    const stop = onSearchRequest(listener);
    const { rerender } = render(<AppHeader {...props} activeTab={props.tabs[0]} viewMode="editor" />);
    fireEvent.click(screen.getByLabelText('search.open'));
    expect(listener).toHaveBeenCalledTimes(1);
    rerender(<AppHeader {...props} activeTab={{ ...props.tabs[0], filePath: '/a.md' }} viewMode="preview" />);
    expect(screen.getByLabelText('search.open')).toBeDisabled();
    rerender(<AppHeader {...props} activeTab={null} viewMode="editor" />);
    expect(screen.getByLabelText('search.open')).toBeDisabled();
    stop();
  });

  // T-AH-08: save-related menu items are disabled when there is no active tab
  it('T-AH-08: disables Save / Save As / Save with Variables when activeTab is null', async () => {
    props.activeTab = null;

    render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('tabs.moreActions'));

    await waitFor(() => {
      expect(screen.getByText('buttons.save')).toBeInTheDocument();
    });

    expect(screen.getByText('buttons.save').closest('li')).toHaveAttribute('aria-disabled', 'true');
    expect(screen.getByText('buttons.saveAs').closest('li')).toHaveAttribute('aria-disabled', 'true');
    expect(screen.getByText('buttons.saveWithVariables').closest('li')).toHaveAttribute('aria-disabled', 'true');
    // Non-save items remain enabled
    expect(screen.getByText('buttons.newFile').closest('li')).not.toHaveAttribute('aria-disabled');
  });

  it('closes all or only the saved tabs, but not the pinned ones', () => {
    const [tab] = props.tabs;
    props.tabs = [{ ...tab, isPinned: true }, { ...tab, id: '2', isModified: true }];
    const { rerender } = render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('tabs.moreActions'));
    expect(screen.getByText('tabs.closeSaved').closest('li')).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(screen.getByText('tabs.closeAll'));
    expect(props.onCloseAllTabs).toHaveBeenCalledTimes(1);
    rerender(<AppHeader {...props} tabs={[tab]} />);
    fireEvent.click(screen.getByLabelText('tabs.moreActions'));
    fireEvent.click(screen.getByText('tabs.closeSaved'));
    expect(props.onCloseSavedTabs).toHaveBeenCalledTimes(1);
  });

  // T-AH-09: view mode toggle button fires onViewModeChange with the new mode
  it('T-AH-09: calls onViewModeChange with the selected mode on toggle click', () => {
    render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('buttons.editorOnly'));
    expect(props.onViewModeChange).toHaveBeenCalledWith('editor');

    fireEvent.click(screen.getByLabelText('buttons.previewOnly'));
    expect(props.onViewModeChange).toHaveBeenCalledWith('preview');
  });

  // T-AH-10: folder tree button toggles the panel when display mode is not 'off'
  it("T-AH-10: calls onFolderTreeToggle when folderTreeDisplayMode is not 'off'", () => {
    render(<AppHeader {...props} />);
    fireEvent.click(screen.getByLabelText('folderTree.toggleExplorer'));
    expect(props.onFolderTreeToggle).toHaveBeenCalledTimes(1);
    expect(props.onOpenFolder).not.toHaveBeenCalled();
    fireEvent.click(screen.getByLabelText('folderTree.openFolder'));
    expect(props.onOpenFolder).toHaveBeenCalledTimes(1);
  });

  // T-AH-11: folder tree button opens a folder when display mode is 'off'
  it("T-AH-11: calls onOpenFolder when folderTreeDisplayMode is 'off'", () => {
    props.folderTreeDisplayMode = 'off';
    render(<AppHeader {...props} />);
    expect(screen.queryByLabelText('folderTree.toggleExplorer')).toBeNull();
    fireEvent.click(screen.getByLabelText('folderTree.openFolder'));
    expect(props.onOpenFolder).toHaveBeenCalledTimes(1);
    expect(props.onFolderTreeToggle).not.toHaveBeenCalled();
  });

  // T-AH-12: 集中モード(臨)のボタンは表示しない
  it('T-AH-12: does not show the Rin button', () => {
    render(<AppHeader {...props} />);
    expect(screen.queryByLabelText('rin.label')).toBeNull();
  });

  describe('buttons of the panels', () => {
    beforeEach(() => terminalStore.reset());
    afterEach(() => terminalStore.reset());

    it('hides the file view only while a terminal can take its space', () => {
      render(<AppHeader {...props} />);
      expect(screen.queryByLabelText('terminal.hideViewer')).toBeNull();
      act(() => terminalStore.open());
      fireEvent.click(screen.getByLabelText('terminal.hideViewer'));
      expect(terminalStore.get().viewerHidden).toBe(true);
      expect(screen.getByTestId('header-file-view')).not.toBeVisible();
      // Its buttons go with it
      expect(screen.queryByLabelText('buttons.editorOnly')).toBeNull();
    });

    it('leaves the terminal buttons to the panel once that reaches the header', () => {
      render(<AppHeader {...props} />);
      expect(screen.getByLabelText('claude.choose')).toBeInTheDocument();
      act(() => { terminalStore.open(); terminalStore.setPosition('bottom'); });
      expect(screen.getByLabelText('terminal.toggle')).toBeInTheDocument();
      expect(screen.queryByLabelText('claude.choose')).toBeNull();
      act(() => terminalStore.setPosition('right'));
      expect(screen.queryByLabelText('terminal.toggle')).toBeNull();
    });

    it('offers the view modes in a menu where there is little room', () => {
      render(<AppHeader {...props} />);
      fireEvent.click(screen.getByLabelText('settings.viewMode.title'));
      fireEvent.click(screen.getByText('buttons.previewOnly'));
      expect(props.onViewModeChange).toHaveBeenCalledWith('preview');
    });
  });

  it('reads the file on screen again, when there is one', () => {
    const onRefreshFile = vi.fn().mockResolvedValue(undefined);
    const { rerender } = render(<AppHeader {...props} onRefreshFile={onRefreshFile} />);
    expect(screen.getByRole('button', { name: 'folderTree.refresh' })).toBeDisabled();
    rerender(<AppHeader {...props} activeTab={{ ...props.activeTab!, filePath: '/a/test.md' }} onRefreshFile={onRefreshFile} />);
    fireEvent.click(screen.getByRole('button', { name: 'folderTree.refresh' }));
    expect(onRefreshFile).toHaveBeenCalledOnce();
  });
});
