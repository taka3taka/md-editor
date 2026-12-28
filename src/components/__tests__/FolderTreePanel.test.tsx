import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { vi, describe, it, expect, beforeEach } from 'vitest';
import type { FolderTreeNode } from '../../types/folderTree';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

// Pin the platform-dependent label so tests don't depend on the jsdom user agent
vi.mock('../../utils/revealInFileManager', () => ({
  getRevealMenuLabelKey: () => 'tabs.revealInFinder',
}));

import FolderTreePanel from '../FolderTreePanel';
import { asMock } from '../../test-utils';

describe('FolderTreePanel', () => {
  let onFileClick: ReturnType<typeof vi.fn>;
  let onToggleExpand: ReturnType<typeof vi.fn>;
  let onOpenFolder: ReturnType<typeof vi.fn>;
  let onCloseFolder: ReturnType<typeof vi.fn>;
  let onRefresh: ReturnType<typeof vi.fn>;
  let onClose: ReturnType<typeof vi.fn>;

  const sampleTree: FolderTreeNode[] = [
    {
      name: 'src',
      path: '/project/src',
      isDirectory: true,
      isExpanded: true,
      isLoading: false,
      children: [
        {
          name: 'index.ts',
          path: '/project/src/index.ts',
          isDirectory: false,
          isExpanded: false,
          isLoading: false,
          children: null,
        },
      ],
    },
    {
      name: 'README.md',
      path: '/project/README.md',
      isDirectory: false,
      isExpanded: false,
      isLoading: false,
      children: null,
    },
  ];

  beforeEach(() => {
    onFileClick = vi.fn();
    onToggleExpand = vi.fn();
    onOpenFolder = vi.fn();
    onCloseFolder = vi.fn();
    onRefresh = vi.fn();
    onClose = vi.fn();
  });

  const defaultProps = () => ({
    rootFolderName: 'project',
    tree: sampleTree,
    isLoading: false,
    onFileClick: asMock<(path: string) => void>(onFileClick),
    onToggleExpand: asMock<(path: string) => void>(onToggleExpand),
    onOpenFolder: asMock<() => void>(onOpenFolder),
    onCloseFolder: asMock<() => void>(onCloseFolder),
    onRefresh: asMock<() => void>(onRefresh),
    onClose: asMock<() => void>(onClose),
  });

  const renderPanel = (overrides = {}) =>
    render(<FolderTreePanel {...defaultProps()} {...overrides} />);

  // T-FTP-01: renders folder and files
  it('T-FTP-01: renders tree nodes', () => {
    renderPanel();
    expect(screen.getByText('src')).toBeInTheDocument();
    expect(screen.getByText('index.ts')).toBeInTheDocument();
    expect(screen.getByText('README.md')).toBeInTheDocument();
  });

  // T-FTP-02: no folder open state
  it('T-FTP-02: shows open folder button when no folder is open', () => {
    renderPanel({ rootFolderName: null });
    expect(screen.getByText('folderTree.noFolderOpen')).toBeInTheDocument();
    expect(screen.getByText('folderTree.openFolder')).toBeInTheDocument();
  });

  // T-FTP-03: open folder button calls onOpenFolder
  it('T-FTP-03: calls onOpenFolder when button is clicked', () => {
    renderPanel({ rootFolderName: null });
    fireEvent.click(screen.getByText('folderTree.openFolder'));
    expect(onOpenFolder).toHaveBeenCalledTimes(1);
  });

  // T-FTP-04: clicking a file calls onFileClick
  it('T-FTP-04: calls onFileClick when a file is clicked', () => {
    renderPanel();
    fireEvent.click(screen.getByText('README.md'));
    expect(onFileClick).toHaveBeenCalledWith('/project/README.md');
  });

  // T-FTP-05: clicking a directory calls onToggleExpand
  it('T-FTP-05: calls onToggleExpand when a directory is clicked', () => {
    renderPanel();
    fireEvent.click(screen.getByText('src'));
    expect(onToggleExpand).toHaveBeenCalledWith('/project/src');
  });

  // T-FTP-06: loading state shows spinner
  it('T-FTP-06: shows loading spinner when isLoading is true', () => {
    renderPanel({ isLoading: true });
    expect(screen.getByRole('progressbar')).toBeInTheDocument();
  });

  // T-FTP-07: empty folder state
  it('T-FTP-07: shows empty folder message when tree is empty', () => {
    renderPanel({ tree: [] });
    expect(screen.getByText('folderTree.emptyFolder')).toBeInTheDocument();
  });

  // T-FTP-08: close button calls onClose
  it('T-FTP-08: calls onClose when close button is clicked', () => {
    renderPanel();
    // Close button is in the header
    const closeButtons = screen.getAllByRole('button');
    const closeBtn = closeButtons.find((btn) =>
      btn.querySelector('[data-testid="CloseIcon"]'),
    );
    expect(closeBtn).toBeDefined();
    fireEvent.click(closeBtn!);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  // T-FTP-09: displays root folder name in header
  it('T-FTP-09: displays root folder name', () => {
    renderPanel({ rootFolderName: 'my-project' });
    expect(screen.getByText('my-project')).toBeInTheDocument();
  });

  // T-FTP-10: displays explorer text when no root folder
  it('T-FTP-10: displays explorer label when rootFolderName is null', () => {
    renderPanel({ rootFolderName: null });
    expect(screen.getByText('folderTree.explorer')).toBeInTheDocument();
  });

  // T-FTP-11: collapsed body is hidden
  it('T-FTP-11: hides body when collapsed is true', () => {
    renderPanel({ collapsed: true });
    expect(screen.queryByText('README.md')).not.toBeInTheDocument();
  });

  // T-FTP-12: refresh button calls onRefresh
  it('T-FTP-12: calls onRefresh when refresh button is clicked', () => {
    renderPanel();
    const refreshButton = screen.getByTitle('folderTree.refresh');
    fireEvent.click(refreshButton);
    expect(onRefresh).toHaveBeenCalledTimes(1);
  });

  // T-FTP-13: active file is highlighted
  it('T-FTP-13: marks active file as selected', () => {
    renderPanel({ activeFilePath: '/project/README.md' });
    const readmeItem = screen.getByText('README.md').closest('[role="button"]');
    expect(readmeItem).toHaveClass('Mui-selected');
  });

  // T-FTP-14: right-click on file shows context menu with rename
  it('T-FTP-14: right-click on file shows rename context menu', () => {
    const onRenameRequest = vi.fn();
    renderPanel({ onRenameRequest: asMock<(path: string) => void>(onRenameRequest) });
    const readmeItem = screen.getByText('README.md').closest('[role="button"]') as HTMLElement;
    fireEvent.contextMenu(readmeItem);
    expect(screen.getByText('folderTree.rename')).toBeInTheDocument();
  });

  // T-FTP-15: clicking rename menu item calls onRenameRequest
  it('T-FTP-15: rename menu item calls onRenameRequest with file path', () => {
    const onRenameRequest = vi.fn();
    renderPanel({ onRenameRequest: asMock<(path: string) => void>(onRenameRequest) });
    const readmeItem = screen.getByText('README.md').closest('[role="button"]') as HTMLElement;
    fireEvent.contextMenu(readmeItem);
    fireEvent.click(screen.getByText('folderTree.rename'));
    expect(onRenameRequest).toHaveBeenCalledWith('/project/README.md');
  });

  // T-FTP-16: right-click on directory does NOT show context menu
  it('T-FTP-16: right-click on directory does not show context menu', () => {
    const onRenameRequest = vi.fn();
    renderPanel({ onRenameRequest: asMock<(path: string) => void>(onRenameRequest) });
    const srcItem = screen.getByText('src').closest('[role="button"]') as HTMLElement;
    fireEvent.contextMenu(srcItem);
    expect(screen.queryByText('folderTree.rename')).not.toBeInTheDocument();
  });

  // T-FTP-17: clicking reveal menu item calls onRevealRequest with file path
  it('T-FTP-17: reveal menu item calls onRevealRequest with file path', () => {
    const onRevealRequest = vi.fn();
    renderPanel({ onRevealRequest: asMock<(path: string) => void>(onRevealRequest) });
    const readmeItem = screen.getByText('README.md').closest('[role="button"]') as HTMLElement;
    fireEvent.contextMenu(readmeItem);
    fireEvent.click(screen.getByText('tabs.revealInFinder'));
    expect(onRevealRequest).toHaveBeenCalledWith('/project/README.md');
  });

  it('copies the paths selected with Ctrl+click, in tree order', () => {
    const onCopyPaths = vi.fn();
    renderPanel({ onCopyPaths });
    fireEvent.click(screen.getByText('README.md'));
    fireEvent.click(screen.getByText('index.ts'), { ctrlKey: true });
    fireEvent.contextMenu(screen.getByText('index.ts'));
    fireEvent.click(screen.getByText(/recentFiles\.copyPath/));
    expect(onCopyPaths).toHaveBeenCalledWith(['/project/src/index.ts', '/project/README.md']);
    // Ctrl+click only selects; it does not open
    expect(onFileClick).toHaveBeenCalledTimes(1);
  });

  it('selects a range with Shift+click', () => {
    const onCopyPaths = vi.fn();
    renderPanel({ onCopyPaths });
    fireEvent.click(screen.getByText('src'));
    fireEvent.click(screen.getByText('README.md'), { shiftKey: true });
    fireEvent.contextMenu(screen.getByText('README.md'));
    fireEvent.click(screen.getByText(/recentFiles\.copyPath/));
    expect(onCopyPaths).toHaveBeenCalledWith(['/project/src', '/project/src/index.ts', '/project/README.md']);
  });

  it('copies a folder path from its context menu without rename items', () => {
    const onCopyPaths = vi.fn();
    renderPanel({ onCopyPaths });
    fireEvent.contextMenu(screen.getByText('src'));
    expect(screen.queryByText('folderTree.rename')).toBeNull();
    fireEvent.click(screen.getByText(/recentFiles\.copyPath/));
    expect(onCopyPaths).toHaveBeenCalledWith(['/project/src']);
  });

  const typeName = (name: string) => {
    const input = screen.getByRole('textbox');
    fireEvent.change(input, { target: { value: name } });
    return input;
  };

  it('creates a file at the top when nothing is selected, and opens it', async () => {
    const onCreate = vi.fn().mockResolvedValue('/project/memo.md');
    renderPanel({ rootPath: '/project', onCreate });
    fireEvent.click(screen.getByTitle('folderTree.newFile'));
    fireEvent.keyDown(typeName('memo'), { key: 'Enter' });
    await waitFor(() => expect(onFileClick).toHaveBeenCalledWith('/project/memo.md'));
    expect(onCreate).toHaveBeenCalledWith('/project', 'memo.md', false);
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('creates inside the folder of the selected file', async () => {
    const onCreate = vi.fn().mockResolvedValue('/project/src/lib');
    renderPanel({ rootPath: '/project', onCreate });
    fireEvent.click(screen.getByText('index.ts'));
    onFileClick.mockClear();
    fireEvent.click(screen.getByTitle('folderTree.newFolder'));
    fireEvent.keyDown(typeName('lib'), { key: 'Enter' });
    await waitFor(() => expect(screen.queryByRole('textbox')).toBeNull());
    expect(onCreate).toHaveBeenCalledWith('/project/src', 'lib', true);
    expect(onFileClick).not.toHaveBeenCalled();
  });

  it('keeps the name field open with a message when the name is taken or not allowed', async () => {
    const onCreate = vi.fn().mockRejectedValue('already exists');
    renderPanel({ rootPath: '/project', onCreate });
    fireEvent.click(screen.getByTitle('folderTree.newFile'));
    fireEvent.keyDown(typeName('README.md'), { key: 'Enter' });
    expect(await screen.findByText('folderTree.createErrorExists')).toBeInTheDocument();
    fireEvent.keyDown(typeName('a/b'), { key: 'Enter' });
    expect(await screen.findByText('folderTree.renameErrorInvalidChar')).toBeInTheDocument();
    expect(onCreate).toHaveBeenCalledTimes(1);
  });

  it('ignores the Enter that confirms Japanese input, and Escape cancels', () => {
    const onCreate = vi.fn();
    renderPanel({ rootPath: '/project', onCreate });
    fireEvent.click(screen.getByTitle('folderTree.newFile'));
    const input = typeName('議事録');
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 229 });
    expect(onCreate).not.toHaveBeenCalled();
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('offers to close the folders while one is open, and to open them otherwise', () => {
    const onToggleAll = vi.fn();
    const { rerender } = render(<FolderTreePanel {...defaultProps()} onToggleAll={onToggleAll} />);
    fireEvent.click(screen.getByTitle('folderTree.collapseAll'));
    expect(onToggleAll).toHaveBeenCalledTimes(1);
    rerender(<FolderTreePanel {...defaultProps()} tree={sampleTree.map((n) => ({ ...n, isExpanded: false }))} onToggleAll={onToggleAll} />);
    expect(screen.getByTitle('folderTree.expandAll')).toBeInTheDocument();
  });

  it('asks to remove the selection, without the items inside a selected folder', () => {
    const onDeleteRequest = vi.fn();
    renderPanel({ onDeleteRequest });
    fireEvent.click(screen.getByText('src'));
    fireEvent.click(screen.getByText('README.md'), { shiftKey: true });
    fireEvent.contextMenu(screen.getByText('README.md'));
    fireEvent.click(screen.getByText(/folderTree\.delete/));
    expect(onDeleteRequest).toHaveBeenCalledWith(['/project/src', '/project/README.md']);
  });

  describe('search', () => {
    const files = [{ path: '/project/docs/deep/plan.md', excerpt: 'the word here' }, { path: '/project/word.md', excerpt: null }];
    const search = (onSearch: ReturnType<typeof vi.fn>, words = 'word') => {
      renderPanel({ rootPath: '/project', onSearch, onToggleAll: vi.fn(), onCreate: vi.fn() });
      fireEvent.click(screen.getByTitle('folderTree.search'));
      fireEvent.change(screen.getByRole('textbox'), { target: { value: words } });
    };

    it('shows only the files that were found, in their folders and with the line', async () => {
      const onSearch = vi.fn().mockResolvedValue({ files, incomplete: false });
      search(onSearch, ' word ');
      expect(await screen.findByText('plan.md')).toBeInTheDocument();
      expect(onSearch).toHaveBeenCalledExactlyOnceWith('word');
      expect(screen.getByText('the word here')).toBeInTheDocument();
      expect(screen.queryByText('README.md')).not.toBeInTheDocument();
      expect(screen.queryByTitle('folderTree.collapseAll')).not.toBeInTheDocument();
      fireEvent.click(screen.getByText('plan.md'));
      expect(onFileClick).toHaveBeenCalledWith('/project/docs/deep/plan.md');
    });

    it('folds a folder of the results without touching the tree', async () => {
      search(vi.fn().mockResolvedValue({ files, incomplete: true }));
      fireEvent.click(await screen.findByText('docs'));
      expect(screen.queryByText('deep')).not.toBeInTheDocument();
      expect(screen.getByText('folderTree.searchIncomplete')).toBeInTheDocument();
      expect(onToggleExpand).not.toHaveBeenCalled();
    });

    it('brings the whole tree back with Escape, but not the one of Japanese input', async () => {
      search(vi.fn().mockResolvedValue({ files: [], incomplete: false }));
      expect(await screen.findByText('folderTree.searchEmpty')).toBeInTheDocument();
      fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Escape', keyCode: 229 });
      expect(screen.queryByText('README.md')).not.toBeInTheDocument();
      fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Escape' });
      expect(screen.getByText('README.md')).toBeInTheDocument();
      expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
    });

    it('does not say that there is nothing when it took too long', async () => {
      search(vi.fn().mockResolvedValue({ files: [], incomplete: true }));
      expect(await screen.findByText('folderTree.searchIncomplete')).toBeInTheDocument();
      expect(screen.queryByText('folderTree.searchEmpty')).not.toBeInTheDocument();
    });

    it('tells when it failed, and leaves the search to create a file', async () => {
      search(vi.fn().mockRejectedValue(new Error('no')));
      expect(await screen.findByText('folderTree.searchFailed')).toBeInTheDocument();
      fireEvent.click(screen.getByTitle('folderTree.newFile'));
      expect(screen.getByText('README.md')).toBeInTheDocument();
      expect(screen.getByRole('textbox')).toHaveAccessibleName('folderTree.newFile');
    });
  });
});
