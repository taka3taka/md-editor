import { joinPath, movablePaths, movedPath, topmostPaths, filterTree } from '../folderTreeUtils';
import { describe, it, expect } from 'vitest';
import { findNodeInTree, updateTreeNode, toggleNodeExpand } from '../folderTreeUtils';
import type { FolderTreeNode } from '../../types/folderTree';

const createNode = (
  name: string,
  path: string,
  isDir: boolean,
  children: FolderTreeNode[] | null = null,
  isExpanded = false
): FolderTreeNode => ({
  name,
  path,
  isDirectory: isDir,
  children,
  isExpanded,
  isLoading: false,
});

const sampleTree: FolderTreeNode[] = [
  createNode('src', '/project/src', true, [
    createNode('index.ts', '/project/src/index.ts', false, []),
    createNode('utils', '/project/src/utils', true, [
      createNode('helper.ts', '/project/src/utils/helper.ts', false, []),
    ], true),
  ], true),
  createNode('README.md', '/project/README.md', false, []),
];

describe('findNodeInTree', () => {
  // T-FTU-01
  it('T-FTU-01: finds root-level node', () => {
    const result = findNodeInTree(sampleTree, '/project/README.md');
    expect(result).not.toBeNull();
    expect(result!.name).toBe('README.md');
  });

  // T-FTU-02
  it('T-FTU-02: finds deeply nested node', () => {
    const result = findNodeInTree(sampleTree, '/project/src/utils/helper.ts');
    expect(result).not.toBeNull();
    expect(result!.name).toBe('helper.ts');
  });

  // T-FTU-03
  it('T-FTU-03: returns null for non-existent path', () => {
    expect(findNodeInTree(sampleTree, '/project/missing')).toBeNull();
  });

  // T-FTU-04
  it('T-FTU-04: returns null for empty tree', () => {
    expect(findNodeInTree([], '/any')).toBeNull();
  });
});

describe('updateTreeNode', () => {
  // T-FTU-05
  it('T-FTU-05: updates a root-level node', () => {
    const result = updateTreeNode(sampleTree, '/project/README.md', (node) => ({
      ...node,
      name: 'UPDATED.md',
    }));
    expect(result[1].name).toBe('UPDATED.md');
    // Original unchanged
    expect(sampleTree[1].name).toBe('README.md');
  });

  // T-FTU-06
  it('T-FTU-06: updates a nested node', () => {
    const result = updateTreeNode(sampleTree, '/project/src/utils/helper.ts', (node) => ({
      ...node,
      isLoading: true,
    }));
    const helperNode = findNodeInTree(result, '/project/src/utils/helper.ts');
    expect(helperNode!.isLoading).toBe(true);
  });

  // T-FTU-07
  it('T-FTU-07: returns unchanged tree when path not found', () => {
    const result = updateTreeNode(sampleTree, '/missing', (node) => ({
      ...node,
      name: 'changed',
    }));
    expect(result[0].name).toBe('src');
    expect(result[1].name).toBe('README.md');
  });
});

describe('toggleNodeExpand', () => {
  // T-FTU-08
  it('T-FTU-08: collapses an expanded node', () => {
    const node = createNode('src', '/src', true, [], true);
    const result = toggleNodeExpand(node);
    expect(result.isExpanded).toBe(false);
  });

  // T-FTU-09
  it('T-FTU-09: marks loading when children are null (not yet loaded)', () => {
    const node = createNode('src', '/src', true, null, false);
    const result = toggleNodeExpand(node);
    expect(result.isLoading).toBe(true);
    expect(result.isExpanded).toBe(false);
  });

  // T-FTU-10
  it('T-FTU-10: expands when children are loaded but collapsed', () => {
    const node = createNode('src', '/src', true, [
      createNode('file.ts', '/src/file.ts', false, []),
    ], false);
    const result = toggleNodeExpand(node);
    expect(result.isExpanded).toBe(true);
  });
});

describe('moving and removing paths', () => {
  it('keeps only the topmost of nested paths, without mixing up similar names', () => {
    expect(topmostPaths(['/p/a', '/p/a/x.md', '/p/ab', 'C:\\w', 'C:\\w\\n.md'])).toEqual(['/p/a', '/p/ab', 'C:\\w']);
  });

  it('does not move a folder into itself or below, nor what is already there', () => {
    expect(movablePaths(['/p/a'], '/p/a')).toEqual([]);
    expect(movablePaths(['/p/a'], '/p/a/b')).toEqual([]);
    expect(movablePaths(['/p/a'], '/p')).toEqual([]);
    expect(movablePaths(['/p/a', '/p/n.md'], '/p/ab')).toEqual(['/p/a', '/p/n.md']);
  });

  it('follows a moved folder, leaving other paths alone', () => {
    expect(movedPath('/p/a/x.md', '/p/a', '/p/b/a')).toBe('/p/b/a/x.md');
    expect(movedPath('/p/ab/x.md', '/p/a', '/p/b/a')).toBe('/p/ab/x.md');
    expect(joinPath('C:\\w', 'n.md')).toBe('C:\\w\\n.md');
  });
});

describe('filterTree', () => {
  const file = (path: string) => createNode(path.split('/').pop()!, path, false);
  const tree = [
    createNode('akf-code', '/akf-code', true),
    createNode('docs', '/docs', true, [file('/docs/akf.md'), file('/docs/other.md')], true),
    createNode('closed', '/closed', true, [file('/closed/akf.md')]),
    file('/か\u3099ぞう.md'),
  ];
  const shape = (nodes: FolderTreeNode[]): unknown[] => nodes.map((node) => (node.children?.length ? [node.path, node.isExpanded, shape(node.children)] : node.path));

  it('keeps matching folders and files of what is shown', () => {
    expect(shape(filterTree(tree, 'AKF-code', new Set()))).toEqual(['/akf-code']);
    expect(shape(filterTree(tree, 'akf', new Set()))).toEqual(['/akf-code', ['/docs', true, ['/docs/akf.md']]]);
    expect(shape(filterTree(tree, 'md akf', new Set(['/docs'])))).toEqual([['/docs', false, ['/docs/akf.md']]]);
    expect(filterTree(tree, 'がぞう', new Set())).toHaveLength(1);
  });
});
