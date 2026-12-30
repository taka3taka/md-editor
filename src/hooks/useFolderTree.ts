import { useState, useCallback, useEffect, useRef } from 'react';
import { FolderTreeNode } from '../types/folderTree';
import { desktopApi } from '../api/desktopApi';
import { storeApi } from '../api/storeApi';
import { collapseAll, isSameOrInside, joinPath, movedPath, findNodeInTree, updateTreeNode, toggleNodeExpand } from '../utils/folderTreeUtils';
import { dirnameOf } from '../utils/imagePathResolver';
import { extractFolderNameFromPath } from '../utils/pathUtils';

/** Paths of the folders currently shown as expanded. */
const expandedPaths = (nodes: FolderTreeNode[]): string[] =>
  nodes.flatMap((node) =>
    node.isDirectory && node.isExpanded ? [node.path, ...expandedPaths(node.children ?? [])] : [],
  );

export const useFolderTree = (showAllFiles: boolean) => {
  const [rootPath, setRootPath] = useState<string | null>(null);
  const [tree, setTree] = useState<FolderTreeNode[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  // Folders to keep open across reloads and restarts. Saving starts only after
  // the saved state has been read, so startup cannot overwrite it with nothing.
  const expandedRef = useRef<string[]>([]);
  const restoredRef = useRef(false);
  // What was open before everything was closed, for opening it again
  const lastExpandedRef = useRef<string[]>([]);

  // Load a single directory level and return nodes
  const loadDirectory = useCallback(async (dirPath: string): Promise<FolderTreeNode[]> => {
    const entries = await desktopApi.readDirectory(dirPath, showAllFiles);
    return entries.map((entry) => ({
      name: entry.name,
      path: entry.path,
      isDirectory: entry.is_directory,
      children: entry.is_directory ? null : [],
      isExpanded: false,
      isLoading: false,
    }));
  }, [showAllFiles]);

  // Re-open the previously expanded folders below a freshly loaded level
  const reopen = useCallback(async (nodes: FolderTreeNode[]): Promise<FolderTreeNode[]> =>
    Promise.all(nodes.map(async (node) => {
      if (!node.isDirectory || !expandedRef.current.includes(node.path)) return node;
      try {
        const children = await reopen(await loadDirectory(node.path));
        return { ...node, children, isExpanded: true };
      } catch {
        return node; // the folder is gone or unreadable
      }
    })), [loadDirectory]);

  // Load tree from a root path
  const loadTree = useCallback(async (path: string) => {
    setIsLoading(true);
    try {
      const nodes = await reopen(await loadDirectory(path));
      setTree(nodes);
    } catch (error) {
      console.error('Failed to load folder tree:', error);
      setTree([]);
    } finally {
      setIsLoading(false);
    }
  }, [loadDirectory, reopen]);

  // Open folder via dialog
  const openFolderAt = useCallback(async (path: string): Promise<string> => {
    setRootPath(path);
    await loadTree(path);
    await storeApi.saveFolderTreeRoot(path);
    return path;
  }, [loadTree]);

  const openFolder = useCallback(async (): Promise<string | null> => {
    const selected = await desktopApi.openFolder();
    return selected ? openFolderAt(selected) : null;
  }, [openFolderAt]);

  // Close folder
  const closeFolder = useCallback(async () => {
    setRootPath(null);
    setTree([]);
    await storeApi.saveFolderTreeRoot(null);
  }, []);

  // Toggle expand/collapse for a directory node
  const toggleExpand = useCallback(async (nodePath: string) => {
    // First pass: mark loading or toggle
    setTree(prev => updateTreeNode(prev, nodePath, toggleNodeExpand));

    // Find the node and load children if needed
    const targetNode = findNodeInTree(tree, nodePath);
    if (targetNode && !targetNode.isExpanded && targetNode.children === null) {
      // Load children
      try {
        const children = await loadDirectory(nodePath);
        setTree(prev => updateTreeNode(prev, nodePath, (node) => ({
          ...node, children, isExpanded: true, isLoading: false,
        })));
      } catch (error) {
        console.error('Failed to load directory children:', error);
        setTree(prev => updateTreeNode(prev, nodePath, (node) => ({
          ...node, children: [], isExpanded: false, isLoading: false,
        })));
      }
    }
  }, [tree, loadDirectory]);

  // Refresh the entire tree
  const refreshTree = useCallback(async () => {
    if (rootPath) {
      await loadTree(rootPath);
    }
  }, [rootPath, loadTree]);

  // Close all folders, or open again those that were open (the top level if none were)
  const toggleAll = useCallback(async () => {
    const open = expandedPaths(tree);
    if (open.length > 0) {
      lastExpandedRef.current = open;
      setTree(collapseAll(tree));
      return;
    }
    const last = lastExpandedRef.current;
    expandedRef.current = last.length > 0 ? last : tree.filter((node) => node.isDirectory).map((node) => node.path);
    setTree(await reopen(tree));
  }, [tree, reopen]);

  // Reload without the spinner. Moved folders stay open at their new place.
  const reloadQuietly = useCallback(async (moves: { from: string; to: string }[] = []) => {
    if (!rootPath) return;
    expandedRef.current = expandedRef.current.map((path) =>
      moves.reduce((current, { from, to }) => movedPath(current, from, to), path));
    setTree(await reopen(await loadDirectory(rootPath)));
  }, [rootPath, reopen, loadDirectory]);

  // Open the folders above `path`. Outside the open folder there is nothing to show.
  const revealPath = useCallback(async (path: string) => {
    if (!rootPath) return;
    const above: string[] = [];
    for (let dir = dirnameOf(path); dir !== rootPath && isSameOrInside(dir, rootPath); dir = dirnameOf(dir)) above.push(dir);
    if (!isSameOrInside(path, rootPath)) return;
    expandedRef.current = [...new Set([...expandedRef.current, ...above])];
    await reloadQuietly();
  }, [rootPath, reloadQuietly]);

  // Create an empty file or folder in `parentPath` and show it. Returns its path.
  const createEntry = useCallback(async (parentPath: string, name: string, isDirectory: boolean): Promise<string> => {
    const path = joinPath(parentPath, name);
    await desktopApi.createPath(path, isDirectory);
    await reloadQuietly();
    return path;
  }, [reloadQuietly]);

  useEffect(() => {
    if (!restoredRef.current || isLoading) return;
    expandedRef.current = expandedPaths(tree);
    void storeApi.saveFolderTreeView?.({ expanded: expandedRef.current });
  }, [tree, isLoading]);

  // Restore root path on mount
  useEffect(() => {
    const restore = async () => {
      const savedRoot = await storeApi.loadFolderTreeRoot();
      const view = await storeApi.loadFolderTreeView?.();
      expandedRef.current = view?.expanded ?? [];
      if (savedRoot) {
        setRootPath(savedRoot);
        await loadTree(savedRoot);
      }
      restoredRef.current = true;
    };
    restore();
  }, [loadTree]);

  // Reload tree when showAllFiles changes
  useEffect(() => {
    if (rootPath) {
      loadTree(rootPath);
    }
  }, [showAllFiles]);

  const rootFolderName = extractFolderNameFromPath(rootPath);

  return {
    rootPath,
    rootFolderName,
    tree,
    isLoading,
    openFolder,
    openFolderAt,
    closeFolder,
    toggleExpand,
    refreshTree,
    toggleAll,
    createEntry,
    reloadQuietly,
    revealPath,
  };
};
