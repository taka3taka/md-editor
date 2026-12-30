import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const disk = vi.hoisted(() => ({ entries: {} as Record<string, { name: string; path: string; is_directory: boolean }[]> }));

vi.mock('../../api/desktopApi', () => ({
  desktopApi: {
    readDirectory: vi.fn(async (path: string) => disk.entries[path] ?? []),
    createPath: vi.fn(async (path: string, isDirectory: boolean) => {
      const at = path.lastIndexOf('/');
      disk.entries[path.slice(0, at)].push({ name: path.slice(at + 1), path, is_directory: isDirectory });
    }),
  },
}));
vi.mock('../../api/storeApi', () => ({
  storeApi: {
    loadFolderTreeRoot: vi.fn().mockResolvedValue('/p'),
    loadFolderTreeView: vi.fn().mockResolvedValue({ expanded: ['/p/a', '/p/a/b'] }),
    saveFolderTreeView: vi.fn(),
  },
}));

import { useFolderTree } from '../useFolderTree';

const dir = (path: string) => ({ name: path.split('/').pop()!, path, is_directory: true });

describe('useFolderTree', () => {
  beforeEach(() => {
    disk.entries = { '/p': [dir('/p/a'), dir('/p/c')], '/p/a': [dir('/p/a/b')], '/p/a/b': [], '/p/c': [] };
  });

  const setup = async () => {
    const { result } = renderHook(() => useFolderTree(false));
    await waitFor(() => expect(result.current.tree[0]?.children?.[0]?.isExpanded).toBe(true));
    return result;
  };

  it('closes all folders and opens the same ones again', async () => {
    const result = await setup();
    await act(() => result.current.toggleAll());
    expect(result.current.tree.map((n) => n.isExpanded)).toEqual([false, false]);
    expect(result.current.tree[0].children?.[0].isExpanded).toBe(false);
    await act(() => result.current.toggleAll());
    expect(result.current.tree.map((n) => n.isExpanded)).toEqual([true, false]);
    expect(result.current.tree[0].children?.[0].isExpanded).toBe(true);
  });

  it('shows a created entry without closing the open folders', async () => {
    const result = await setup();
    await act(async () => {
      expect(await result.current.createEntry('/p/a/b', 'n.md', false)).toBe('/p/a/b/n.md');
    });
    expect(result.current.tree[0].children?.[0].children?.map((n) => n.name)).toEqual(['n.md']);
  });

  it('opens the folders above a file, and leaves the tree alone for one outside', async () => {
    const result = await setup();
    disk.entries['/p/c'] = [dir('/p/c/d')];
    disk.entries['/p/c/d'] = [];
    await act(() => result.current.revealPath('/p/c/d/x.png'));
    const c = result.current.tree[1];
    expect([c.isExpanded, c.children?.[0].isExpanded]).toEqual([true, true]);
    expect(result.current.tree[0].isExpanded).toBe(true);
    const before = result.current.tree;
    await act(() => result.current.revealPath('/other/x.png'));
    expect(result.current.tree).toBe(before);
  });

  it('keeps a moved folder open at its new place', async () => {
    const result = await setup();
    disk.entries = { '/p': [dir('/p/c')], '/p/c': [dir('/p/c/a')], '/p/c/a': [dir('/p/c/a/b')], '/p/c/a/b': [] };
    await act(() => result.current.toggleExpand('/p/c'));
    await act(() => result.current.reloadQuietly([{ from: '/p/a', to: '/p/c/a' }]));
    expect(result.current.tree[0].children?.[0]).toMatchObject({ path: '/p/c/a', isExpanded: true });
  });
});
