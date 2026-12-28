import { FolderTreeNode } from '../types/folderTree';
import { dirnameOf } from './imagePathResolver';

/**
 * Recursively find a node in the tree by path.
 */
export const findNodeInTree = (nodes: FolderTreeNode[], targetPath: string): FolderTreeNode | null => {
  for (const node of nodes) {
    if (node.path === targetPath) return node;
    if (node.children) {
      const found = findNodeInTree(node.children, targetPath);
      if (found) return found;
    }
  }
  return null;
};

/**
 * Recursively update a node in the tree by path using an update function.
 */
export const updateTreeNode = (
  nodes: FolderTreeNode[],
  targetPath: string,
  updateFn: (node: FolderTreeNode) => FolderTreeNode
): FolderTreeNode[] => {
  return nodes.map(node => {
    if (node.path === targetPath) {
      return updateFn(node);
    } else if (node.children && node.children.length > 0) {
      return { ...node, children: updateTreeNode(node.children, targetPath, updateFn) };
    }
    return node;
  });
};

/**
 * Toggle expand state of a node synchronously.
 * If expanded, collapse. If children are null, mark loading. Otherwise expand.
 */
export const toggleNodeExpand = (node: FolderTreeNode): FolderTreeNode => {
  if (node.isExpanded) {
    return { ...node, isExpanded: false };
  } else if (node.children === null) {
    return { ...node, isLoading: true };
  } else {
    return { ...node, isExpanded: true };
  }
};

/** Close every folder in the tree. */
export const collapseAll = (nodes: FolderTreeNode[]): FolderTreeNode[] =>
  nodes.map((node) => (node.isDirectory
    ? { ...node, isExpanded: false, children: node.children && collapseAll(node.children) }
    : node));

/** Whether `path` is `ancestor` itself or something below it. */
export const isSameOrInside = (path: string, ancestor: string): boolean =>
  path === ancestor || path.startsWith(`${ancestor}/`) || path.startsWith(`${ancestor}\\`);

/** Leave out what already belongs to another path in the list. */
export const topmostPaths = (paths: string[]): string[] =>
  paths.filter((path) => !paths.some((other) => other !== path && isSameOrInside(path, other)));

/** What a drop on `targetDir` really moves: not what is there already, nor a folder into itself. */
export const movablePaths = (paths: string[], targetDir: string): string[] =>
  topmostPaths(paths).filter((path) => dirnameOf(path) !== targetDir && !isSameOrInside(targetDir, path));

/** `path` after `from` was moved to `to`. */
export const movedPath = (path: string, from: string, to: string): string =>
  (isSameOrInside(path, from) ? to + path.slice(from.length) : path);

export const baseName = (path: string): string => path.split(/[\\/]/).pop() ?? path;

export const joinPath = (dir: string, name: string): string => {
  const separator = dir.includes('\\') ? '\\' : '/';
  return dir.endsWith(separator) ? dir + name : dir + separator + name;
};

/** The tree with only `paths` and the folders they are in, open unless in `folded`. Keeps the order of `paths`. */
export const treeOfPaths = (root: string, paths: string[], folded: ReadonlySet<string>): FolderTreeNode[] => {
  const top: FolderTreeNode[] = [];
  const folders = new Map<string, FolderTreeNode[]>();
  const add = (list: FolderTreeNode[], path: string, children: FolderTreeNode[] | null) =>
    list.push({ name: baseName(path), path, isDirectory: children !== null, children: children ?? [], isExpanded: children !== null && !folded.has(path), isLoading: false });
  for (const path of paths) {
    let list = top;
    for (let at = root.replace(/[\\/]+$/, '').length + 1; at < path.length; at += 1) {
      if (!/[\\/]/.test(path[at])) continue;
      const folder = path.slice(0, at);
      let children = folders.get(folder);
      if (!children) {
        children = [];
        folders.set(folder, children);
        add(list, folder, children);
      }
      list = children;
    }
    add(list, path, null);
  }
  return top;
};
