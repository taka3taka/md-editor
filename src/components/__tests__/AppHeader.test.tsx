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

import AppHeader from '../AppHeader';
import { storeApi } from '../../api/storeApi';
import { terminalStore } from '../../utils/terminalStore';
import type { Tab } from '../../types/tab';
import type { FolderTreeDisplayMode } from '../../types/folderTree';

describe('AppHeader', () => {
  const createDefaultProps = () => ({
    tabs: [{ id: '1', title: 'a.md', content: '', isModified: false, isNew: false }] as Tab[],
    activeTab: { id: '1', title: 'test.md', content: '', isModified: false, isNew: false } as Tab | null,
    folderTreePanelOpen: false,
    folderTreeDisplayMode: 'persistent' as FolderTreeDisplayMode,
    rinActive: false,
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
      // In its place is the button that brings it back
      fireEvent.click(screen.getByLabelText('terminal.showViewer'));
      expect(terminalStore.get().viewerHidden).toBe(false);
      expect(screen.queryByLabelText('terminal.showViewer')).toBeNull();
    });

    it('shows where each panel is, and whether it is shown', () => {
      const icon = (label: string) => { const button = screen.getByLabelText(label); return `${button.dataset.side} ${button.getAttribute('aria-expanded')}`; };
      const { rerender } = render(<AppHeader {...props} folderTreePanelOpen />);
      expect(icon('folderTree.toggleExplorer')).toBe('left true');
      rerender(<AppHeader {...props} folderTreePanelOpen={false} />);
      expect(icon('folderTree.toggleExplorer')).toBe('left false');
      act(() => { terminalStore.open(); terminalStore.setPosition('right'); });
      expect(icon('terminal.hideViewer')).toBe('left true');
      act(() => terminalStore.setViewerHidden(true));
      expect(icon('terminal.showViewer')).toBe('left false');
      // Only the list is left, which has the button for the terminal
      act(() => terminalStore.toggle());
      expect(screen.queryByLabelText('terminal.hideViewer')).toBeNull();
      expect(screen.queryByLabelText('terminal.toggle')).toBeNull();
      act(() => terminalStore.toggleList());
      expect([icon('terminal.toggle'), icon('terminal.showList')]).toEqual(['right false', 'right false']);
      fireEvent.click(screen.getByLabelText('terminal.showList'));
      expect(terminalStore.get()).toMatchObject({ visible: true, screenHidden: true, listHidden: false });
      act(() => { terminalStore.toggle(); terminalStore.swap(); });
      expect([icon('terminal.hideViewer'), icon('folderTree.toggleExplorer')]).toEqual(['right true', 'right false']);
      act(() => terminalStore.setPosition('bottom'));
      expect(icon('terminal.hideViewer')).toBe('up true');
      act(() => terminalStore.swap());
    });

    it('leaves the terminal buttons to the panel once that reaches the header', () => {
      render(<AppHeader {...props} />);
      expect(screen.getByLabelText('claude.choose')).toBeInTheDocument();
      act(() => { terminalStore.open(); terminalStore.setPosition('bottom'); });
      expect(screen.queryByLabelText('terminal.toggle')).toBeNull();
      expect(screen.queryByLabelText('claude.choose')).toBeNull();
      act(() => terminalStore.setPosition('right'));
      expect(screen.queryByLabelText('terminal.toggle')).toBeNull();
    });

  });
});
