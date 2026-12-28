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

/** Every word of `query` is in the name. macOS can keep accents and voiced marks apart from the letters. */
export const nameHasWords = (name: string, query: string): boolean => {
  const lower = name.normalize('NFC').toLowerCase();
  return query.normalize('NFC').toLowerCase().split(/\s+/).every((word) => lower.includes(word));
};

/**
 * What is shown of the tree, with only the files and folders that have the words in their name.
 * A folder that has them keeps all it contains; others stay for what is in them, open unless in `folded`.
 */
export const filterTree = (nodes: FolderTreeNode[], query: string, folded: ReadonlySet<string>): FolderTreeNode[] =>
  nodes.flatMap((node) => {
    if (nameHasWords(node.name, query)) return [node];
    const children = node.isDirectory && node.isExpanded ? filterTree(node.children ?? [], query, folded) : [];
    return children.length > 0 ? [{ ...node, children, isExpanded: !folded.has(node.path) }] : [];
  });
