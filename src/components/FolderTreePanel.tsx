import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Box,
  Typography,
  List,
  ListItemButton,
  ListItemIcon,
  ListItemText,
  Collapse,
  Button,
  CircularProgress,
  Menu,
  InputBase,
  SvgIcon,
  MenuItem as MuiMenuItem,
} from '@mui/material';
import {
  Refresh,
  Folder,
  FolderOpen,
  FolderOpenOutlined,
  FolderOff,
  InsertDriveFile,
  ExpandMore,
  ChevronRight,
  FilterList,
  Search,
  CreateNewFolder,
  CreateNewFolderOutlined,
  NoteAddOutlined,
  DriveFileRenameOutline,
  ContentCopy,
  TerminalOutlined,
  DeleteOutline,
} from '@mui/icons-material';
import {
  DndContext,
  DragOverlay,
  PointerSensor,
  pointerWithin,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
  type CollisionDetection,
  type Modifier,
} from '@dnd-kit/core';
import { useTranslation } from 'react-i18next';
import { FolderTreeNode } from '../types/folderTree';
import { getRevealMenuLabelKey } from '../utils/revealInFileManager';
import { terminalStore } from '../utils/terminalStore';
import { AGENTS, AGENT_KINDS } from '../utils/agents';
import { AgentIcon } from './AgentMenu';
import PanelToggle from './PanelToggle';
import TipButton from './TipButton';
import { dirnameOf } from '../utils/imagePathResolver';
import { PANEL_ROW_SX } from '../constants/layout';
import { baseName, movablePaths, topmostPaths, filterTree, nameHasWords } from '../utils/folderTreeUtils';

interface FolderTreePanelProps {
  rootFolderName: string | null;
  tree: FolderTreeNode[];
  isLoading: boolean;
  activeFilePath?: string;
  onFileClick: (filePath: string) => void;
  onToggleExpand: (nodePath: string) => void;
  onOpenFolder: () => void;
  onCloseFolder: () => void;
  onRefresh: () => void;
  rootPath?: string | null;
  /** Close all folders, or open them again. */
  onToggleAll?: () => void;
  /** Opens the search in the text of the files. */
  onSearchText?: () => void;
  /** Creates an empty file or folder and returns its path. */
  onCreate?: (parentPath: string, name: string, isDirectory: boolean) => Promise<string>;
  onClose?: () => void;
  onHeaderClick?: () => void;
  collapsed?: boolean;
  width?: number;
  /** At the right edge of the window. */
  onRight?: boolean;
  onRenameRequest?: (filePath: string) => void;
  onRevealRequest?: (filePath: string) => void;
  onCopyPaths?: (paths: string[]) => void;
  onDeleteRequest?: (paths: string[]) => void;
  onMovePaths?: (paths: string[], targetDir: string) => void;
}

interface TreeNodeProps {
  node: FolderTreeNode;
  depth: number;
  activeFilePath?: string;
  selected: ReadonlySet<string>;
  onNodeClick: (node: FolderTreeNode, event: React.MouseEvent) => void;
  onNodeContextMenu: (node: FolderTreeNode, event: React.MouseEvent) => void;
  draft: Draft | null;
  renderDraft: (depth: number) => React.ReactNode;
  /** Folder that would receive what is being dragged. */
  dropDir: string | null;
}

const ROOT_DROP_ID = ':root';

/** The row under the pointer, or the panel itself; nothing outside the panel. */
const detectDrop: CollisionDetection = (args) => {
  const hits = pointerWithin(args);
  if (!hits.some((hit) => hit.id === ROOT_DROP_ID)) return [];
  const rows = hits.filter((hit) => hit.id !== ROOT_DROP_ID);
  return rows.length > 0 ? rows : hits;
};

/** Keeps the dragged label to the lower right of the pointer, off the row it points at. */
const besidePointer: Modifier = ({ activatorEvent, activeNodeRect, transform }) =>
  (activatorEvent instanceof PointerEvent && activeNodeRect
    ? {
      ...transform,
      x: transform.x + activatorEvent.clientX - activeNodeRect.left + 12,
      y: transform.y + activatorEvent.clientY - activeNodeRect.top + 12,
    }
    : transform);

/** The scrolling part of the panel. Dropping on its empty area moves to the top folder. */
const TreeBody: React.FC<{ rootPath?: string | null; highlighted: boolean; onEmptyClick: () => void; children: React.ReactNode }> = ({
  rootPath, highlighted, onEmptyClick, children,
}) => {
  const { setNodeRef } = useDroppable({ id: ROOT_DROP_ID, data: { dir: rootPath }, disabled: !rootPath });
  return (
    <Box
      ref={setNodeRef}
      sx={{ flex: 1, overflow: 'auto', pb: 3, ...(highlighted && { bgcolor: 'action.hover' }) }}
      // Clicking the empty area drops the selection, so new entries go to the top
      onClick={(e) => { if (e.target === e.currentTarget) onEmptyClick(); }}
    >
      {children}
    </Box>
  );
};

/** A file or folder whose name is being typed. */
interface Draft {
  parentPath: string;
  isDirectory: boolean;
}

/** Two stacked squares with a minus (close all) or a plus (open again). */
const ToggleAllIcon: React.FC<{ open: boolean }> = ({ open }) => (
  <SvgIcon sx={{ fontSize: 16 }}>
    <path d="M8 3h13v13h-3v-1.5h1.5v-10h-10V6H8z" />
    <path fillRule="evenodd" d="M3 8h13v13H3zm1.5 1.5v10h10v-10z" />
    <path d={open ? 'M6.5 13.75h6v1.5h-6z' : 'M6.5 13.75h2.25V11.5h1.5v2.25h2.25v1.5h-2.25v2.25h-1.5v-2.25H6.5z'} />
  </SvgIcon>
);

/** Name field shown in the tree. Enter creates, Escape or leaving it empty cancels. */
const DraftRow: React.FC<{
  depth: number;
  isDirectory: boolean;
  onSubmit: (name: string) => Promise<string | null>;
  onCancel: () => void;
}> = ({ depth, isDirectory, onSubmit, onCancel }) => {
  const { t } = useTranslation();
  const [name, setName] = useState('');
  const [error, setError] = useState<string | null>(null);
  const busyRef = useRef(false);

  const submit = async () => {
    if (!name.trim()) return onCancel();
    if (busyRef.current) return;
    busyRef.current = true;
    setError(await onSubmit(name.trim()));
    busyRef.current = false;
  };

  return (
    <Box sx={{ pl: 1 + depth * 2, pr: 1, py: 0.25 }}>
      <Box sx={{ display: 'flex', alignItems: 'center', minHeight: 24 }}>
        <Box sx={{ minWidth: 20 }} />
        <Box sx={{ minWidth: 24, display: 'flex' }}>
          {isDirectory
            ? <Folder sx={{ fontSize: 18 }} color="primary" />
            : <InsertDriveFile sx={{ fontSize: 18 }} color="action" />}
        </Box>
        <InputBase
          autoFocus
          fullWidth
          value={name}
          inputProps={{ 'aria-label': t(isDirectory ? 'folderTree.newFolder' : 'folderTree.newFile'), spellCheck: false }}
          onChange={(e) => { setName(e.target.value); setError(null); }}
          onBlur={() => { if (!name.trim()) onCancel(); }}
          onKeyDown={(e) => {
            e.stopPropagation();
            // 229: the Enter that only confirms Japanese input
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === 'Enter') void submit();
            if (e.key === 'Escape') onCancel();
          }}
          sx={{ fontSize: '0.8rem', border: 1, borderColor: error ? 'error.main' : 'primary.main', '& input': { px: 0.5, py: 0.125 } }}
        />
      </Box>
      {error && <Typography role="alert" variant="caption" color="error" sx={{ display: 'block', pl: 5.5 }}>{error}</Typography>}
    </Box>
  );
};

/** Nodes in the order they appear on screen. */
const visibleNodes = (nodes: FolderTreeNode[]): FolderTreeNode[] =>
  nodes.flatMap((node) =>
    node.isDirectory && node.isExpanded ? [node, ...visibleNodes(node.children ?? [])] : [node],
  );

const TreeNode: React.FC<TreeNodeProps> = ({
  node,
  depth,
  activeFilePath,
  selected,
  onNodeClick,
  onNodeContextMenu,
  draft,
  renderDraft,
  dropDir,
}) => {
  const { setNodeRef: setDragRef, listeners } = useDraggable({ id: node.path });
  // Dropping on a file means the folder it is in
  const { setNodeRef: setDropRef } = useDroppable({ id: node.path, data: { dir: node.isDirectory ? node.path : dirnameOf(node.path) } });
  const isActive = !node.isDirectory && !!activeFilePath && node.path === activeFilePath;
  const rowRef = useRef<HTMLElement | null>(null);
  useEffect(() => { if (isActive) rowRef.current?.scrollIntoView?.({ block: 'nearest' }); }, [isActive]);

  return (
    <>
      <ListItemButton
        ref={(element: HTMLElement | null) => { rowRef.current = element; setDragRef(element); setDropRef(element); }}
        {...listeners}
        onClick={(e) => onNodeClick(node, e)}
        onContextMenu={(e) => onNodeContextMenu(node, e)}
        selected={selected.size > 0 ? selected.has(node.path) : !!isActive}
        aria-selected={selected.has(node.path)}
        sx={{
          pl: 1 + depth * 2,
          py: 0.25,
          minHeight: 28,
          ...(dropDir === node.path && { bgcolor: 'action.focus', outline: '1px solid', outlineColor: 'primary.main', outlineOffset: -1 }),
        }}
      >
        {node.isDirectory ? (
          <ListItemIcon sx={{ minWidth: 20 }}>
            {node.isLoading ? (
              <CircularProgress size={14} />
            ) : node.isExpanded ? (
              <ExpandMore sx={{ fontSize: 16 }} />
            ) : (
              <ChevronRight sx={{ fontSize: 16 }} />
            )}
          </ListItemIcon>
        ) : (
          <Box sx={{ minWidth: 20 }} />
        )}
        <ListItemIcon sx={{ minWidth: 24 }}>
          {node.isDirectory ? (
            node.isExpanded ? (
              <FolderOpen sx={{ fontSize: 18 }} color="primary" />
            ) : (
              <Folder sx={{ fontSize: 18 }} color="primary" />
            )
          ) : (
            <InsertDriveFile sx={{ fontSize: 18 }} color="action" />
          )}
        </ListItemIcon>
        <ListItemText
          primary={node.name}
          primaryTypographyProps={{
            variant: 'body2',
            noWrap: true,
            sx: {
              fontSize: '0.8rem',
              fontWeight: isActive ? 600 : 400,
            },
          }}
        />
      </ListItemButton>
      {node.isDirectory && node.isExpanded && node.children && (
        <Collapse in={node.isExpanded} timeout="auto" unmountOnExit>
          <List dense disablePadding>
            {draft?.parentPath === node.path && renderDraft(depth + 1)}
            {node.children.map((child) => (
              <TreeNode
                key={child.path}
                node={child}
                depth={depth + 1}
                activeFilePath={activeFilePath}
                selected={selected}
                onNodeClick={onNodeClick}
                onNodeContextMenu={onNodeContextMenu}
                draft={draft}
                renderDraft={renderDraft}
                dropDir={dropDir}
              />
            ))}
          </List>
        </Collapse>
      )}
    </>
  );
};

const FolderTreePanel: React.FC<FolderTreePanelProps> = ({
  rootFolderName,
  tree,
  isLoading,
  activeFilePath,
  onFileClick,
  onToggleExpand,
  onOpenFolder,
  onCloseFolder,
  onRefresh,
  rootPath,
  onToggleAll,
  onSearchText,
  onCreate,
  onClose,
  onHeaderClick,
  collapsed = false,
  width = 280,
  onRight = false,
  onRenameRequest,
  onRevealRequest,
  onCopyPaths,
  onDeleteRequest,
  onMovePaths,
}) => {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const anchorRef = useRef<string | null>(null);
  // A selection hides which file is open, so it ends when another file opens
  useEffect(() => {
    if (activeFilePath) setSelected((now) => (now.size === 0 || now.has(activeFilePath) ? now : new Set()));
  }, [activeFilePath]);
  const [menu, setMenu] = useState<{ x: number; y: number; node: FolderTreeNode } | null>(null);

  // The field is shown while this is not null
  const [words, setWords] = useState<string | null>(null);
  const query = words?.trim() ?? '';
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const shownTree = useMemo(() => (query ? filterTree(tree, query, folded) : tree), [query, folded, tree]);
  const toggleFolder = (path: string) => {
    if (!query || nameHasWords(baseName(path), query)) return onToggleExpand(path);
    const next = new Set(folded);
    if (!next.delete(path)) next.add(path);
    return setFolded(next);
  };

  // Click opens, Ctrl/Cmd+click adds or removes, Shift+click selects a range
  const handleNodeClick = (node: FolderTreeNode, event: React.MouseEvent) => {
    if (event.shiftKey && anchorRef.current) {
      const paths = visibleNodes(shownTree).map((n) => n.path);
      const [from, to] = [paths.indexOf(anchorRef.current), paths.indexOf(node.path)].sort((a, b) => a - b);
      if (from >= 0) {
        setSelected(new Set(paths.slice(from, to + 1)));
        return;
      }
    }
    anchorRef.current = node.path;
    if (event.ctrlKey || event.metaKey) {
      const next = new Set(selected);
      if (!next.delete(node.path)) next.add(node.path);
      setSelected(next);
      return;
    }
    setSelected(new Set([node.path]));
    if (node.isDirectory) {
      toggleFolder(node.path);
    } else {
      onFileClick(node.path);
    }
  };

  const [draft, setDraft] = useState<Draft | null>(null);
  const anyExpanded = tree.some((node) => node.isDirectory && node.isExpanded);

  // New entries go into the selected folder, next to the selected file, or to the top
  const startDraft = (isDirectory: boolean) => {
    if (!rootPath) return;
    setWords(null);
    const target = visibleNodes(tree).find((node) => node.path === anchorRef.current && selected.has(node.path));
    if (target?.isDirectory && !target.isExpanded) onToggleExpand(target.path);
    const parentPath = !target ? rootPath : target.isDirectory ? target.path : dirnameOf(target.path);
    setDraft({ parentPath, isDirectory });
  };

  /** Returns the message to show when the entry could not be created. */
  const submitDraft = async (name: string): Promise<string | null> => {
    if (!draft || !onCreate) return null;
    if (/[/\\]/.test(name)) return t('folderTree.renameErrorInvalidChar');
    if (name.startsWith('.')) return t('folderTree.createErrorHidden');
    // The tree lists files by extension, so a bare name becomes a Markdown file
    const fullName = draft.isDirectory || name.includes('.') ? name : `${name}.md`;
    try {
      const path = await onCreate(draft.parentPath, fullName, draft.isDirectory);
      setDraft(null);
      anchorRef.current = path;
      setSelected(new Set([path]));
      if (!draft.isDirectory) onFileClick(path);
      return null;
    } catch (error) {
      return t(String(error).includes('already exists') ? 'folderTree.createErrorExists' : 'folderTree.createFailed');
    }
  };

  const renderDraft = (depth: number) => draft && (
    <DraftRow
      key={`${draft.parentPath}:${draft.isDirectory}`}
      depth={depth}
      isDirectory={draft.isDirectory}
      onSubmit={submitDraft}
      onCancel={() => setDraft(null)}
    />
  );

  // Right-click outside the selection replaces it; inside keeps it
  const handleNodeContextMenu = (node: FolderTreeNode, event: React.MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    if (!selected.has(node.path)) {
      anchorRef.current = node.path;
      setSelected(new Set([node.path]));
    }
    setMenu({ x: event.clientX, y: event.clientY, node });
  };

  // Items hidden inside a collapsed folder are not copied
  const selectedPaths = visibleNodes(shownTree).map((n) => n.path).filter((path) => selected.has(path));
  const singleFile = menu && selectedPaths.length <= 1 && !menu.node.isDirectory ? menu.node : null;
  // A few pixels of movement start a drag, so clicks keep working
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 6 } }));
  const [dragged, setDragged] = useState<string[]>([]);
  const [dropDir, setDropDir] = useState<string | null>(null);
  const dropTarget = (dir?: string | null) =>
    (dir && onMovePaths && movablePaths(dragged, dir).length > 0 ? dir : null);
  const endDrag = () => {
    setDragged([]);
    setDropDir(null);
  };
  const runFromMenu = (action: () => void) => {
    setMenu(null);
    action();
  };

  return (
    <Box
      sx={{
        width,
        minWidth: width,
        display: 'flex',
        flexDirection: 'column',
        height: '100%',
        [onRight ? 'borderLeft' : 'borderRight']: 1,
        borderColor: 'divider',
        bgcolor: 'background.paper',
      }}
    >
      {/* Where it is */}
      <Box
        sx={{
          ...PANEL_ROW_SX,
          gap: 0.5,
          borderBottom: 1,
          borderColor: 'divider',
          ...(onHeaderClick && {
            cursor: 'pointer',
            '&:hover': { bgcolor: 'action.hover' },
          }),
        }}
        onClick={onHeaderClick}
      >
        {onHeaderClick && (
          <ExpandMore
            sx={{
              fontSize: 16,
              color: 'text.secondary',
              transform: collapsed ? 'rotate(-90deg)' : 'rotate(0deg)',
              transition: 'transform 0.2s',
            }}
          />
        )}
        {/* Short of room it loses its beginning, as the end tells it apart */}
        <Typography component="div" color="text.secondary" title={rootPath ?? undefined} sx={{ flex: 1, minWidth: 0, fontSize: '0.75rem', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', direction: 'rtl', textAlign: 'left' }}>
          <bdi dir="ltr">{(rootFolderName && rootPath) || rootFolderName || t('folderTree.explorer')}</bdi>
        </Typography>
        {onClose && (
          <Box sx={{ display: 'flex' }} onClick={(e) => e.stopPropagation()}><PanelToggle label={t('folderTree.toggleExplorer')} open side={onRight ? 'right' : 'left'} onClick={onClose} /></Box>
        )}
      </Box>

      {/* What can be done there */}
      {rootFolderName && !collapsed && (
        <Box role="toolbar" aria-label={t('folderTree.explorer')} sx={{ ...PANEL_ROW_SX, flexWrap: 'wrap', gap: '2px', borderBottom: 1, borderColor: 'divider' }}>
          {onSearchText && (
            <TipButton label={t('textSearch.title')} onClick={onSearchText}>
              <Search />
            </TipButton>
          )}
          <TipButton label={t('folderTree.refresh')} onClick={onRefresh}>
            <Refresh />
          </TipButton>
          <TipButton label={t('folderTree.filter')} onClick={() => setWords(words === null ? '' : null)} aria-pressed={words !== null} color={words === null ? 'default' : 'primary'}>
            <FilterList />
          </TipButton>
          {onCreate && (
            <>
              <TipButton label={t('folderTree.newFolder')} onClick={() => startDraft(true)}>
                <CreateNewFolderOutlined />
              </TipButton>
              <TipButton label={t('folderTree.newFile')} onClick={() => startDraft(false)}>
                <NoteAddOutlined />
              </TipButton>
            </>
          )}
          {onToggleAll && !query && (
            <TipButton label={t(anyExpanded ? 'folderTree.collapseAll' : 'folderTree.expandAll')} onClick={onToggleAll}>
              <ToggleAllIcon open={anyExpanded} />
            </TipButton>
          )}
          <TipButton label={t('folderTree.openFolder')} onClick={onOpenFolder}>
            <FolderOpenOutlined />
          </TipButton>
          <TipButton label={t('folderTree.closeFolder')} onClick={onCloseFolder}>
            <FolderOff />
          </TipButton>
        </Box>
      )}

      {rootFolderName && !collapsed && words !== null && (
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, px: 1, py: 0.5, borderBottom: 1, borderColor: 'divider' }}>
          <InputBase
            autoFocus
            fullWidth
            value={words}
            placeholder={t('folderTree.filter')}
            inputProps={{ 'aria-label': t('folderTree.filter'), spellCheck: false }}
            onChange={(e) => { setWords(e.target.value); setFolded(new Set()); }}
            onKeyDown={(e) => {
              e.stopPropagation();
              // 229: the Escape that only gives up Japanese input
              if (e.key === 'Escape' && !e.nativeEvent.isComposing && e.keyCode !== 229) setWords(null);
            }}
            sx={{ fontSize: '0.8rem', border: 1, borderColor: 'divider', borderRadius: '3px', '&.Mui-focused': { borderColor: 'primary.main' }, '& input': { px: 0.75, py: 0.375 } }}
          />
        </Box>
      )}

      {/* Body */}
      {!collapsed && <DndContext
        sensors={sensors}
        collisionDetection={detectDrop}
        onDragStart={({ active }) => {
          const path = String(active.id);
          setDragged(selected.has(path) ? selectedPaths : [path]);
        }}
        onDragOver={({ over }) => setDropDir(dropTarget(over?.data.current?.dir))}
        onDragCancel={endDrag}
        onDragEnd={({ over }) => {
          const target = dropTarget(over?.data.current?.dir);
          endDrag();
          if (target) onMovePaths?.(dragged, target);
        }}
      >
      <TreeBody rootPath={rootPath} highlighted={dropDir !== null && dropDir === rootPath} onEmptyClick={() => setSelected(new Set())}>
        {rootFolderName && !isLoading && draft?.parentPath === rootPath && renderDraft(0)}
        {!rootFolderName ? (
          <Box sx={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', p: 3, gap: 2 }}>
            <Typography variant="body2" color="text.secondary" textAlign="center">
              {t('folderTree.noFolderOpen')}
            </Typography>
            <Button
              variant="outlined"
              startIcon={<CreateNewFolder />}
              onClick={onOpenFolder}
              size="small"
            >
              {t('folderTree.openFolder')}
            </Button>
          </Box>
        ) : isLoading ? (
          <Box sx={{ display: 'flex', justifyContent: 'center', p: 2 }}>
            <CircularProgress size={24} />
          </Box>
        ) : query && shownTree.length === 0 ? (
          <Typography role="status" variant="body2" color="text.secondary" sx={{ p: 2 }}>{t('folderTree.filterEmpty')}</Typography>
        ) : shownTree.length === 0 ? (
          <Box sx={{ p: 2 }}>
            <Typography variant="body2" color="text.secondary">
              {t('folderTree.emptyFolder')}
            </Typography>
          </Box>
        ) : (
          <List dense disablePadding>
            {shownTree.map((node) => (
              <TreeNode
                key={node.path}
                node={node}
                depth={0}
                activeFilePath={activeFilePath}
                selected={selected}
                onNodeClick={handleNodeClick}
                onNodeContextMenu={handleNodeContextMenu}
                draft={draft}
                renderDraft={renderDraft}
                dropDir={dropDir}
              />
            ))}
          </List>
        )}
      </TreeBody>
      <DragOverlay dropAnimation={null} modifiers={[besidePointer]}>
        {dragged.length > 0 && (
          <Box sx={{ display: 'inline-block', px: 1, py: 0.25, fontSize: '0.75rem', bgcolor: 'background.paper', color: 'text.primary', border: 1, borderColor: 'divider', borderRadius: '3px', boxShadow: 2, whiteSpace: 'nowrap' }}>
            {dragged.length === 1 ? baseName(dragged[0]) : t('folderTree.dragCount', { count: dragged.length })}
          </Box>
        )}
      </DragOverlay>
      </DndContext>}

      <Menu
        open={menu !== null}
        onClose={() => setMenu(null)}
        anchorReference="anchorPosition"
        anchorPosition={menu ? { top: menu.y, left: menu.x } : undefined}
      >
        <MuiMenuItem onClick={() => runFromMenu(() => onCopyPaths?.(selectedPaths))}>
          <ListItemIcon>
            <ContentCopy fontSize="small" />
          </ListItemIcon>
          <ListItemText>
            {t('recentFiles.copyPath')}
            {selectedPaths.length > 1 && ` (${selectedPaths.length})`}
          </ListItemText>
        </MuiMenuItem>
        {menu && selectedPaths.length <= 1 && (
          <MuiMenuItem
            onClick={() => runFromMenu(() => terminalStore.open(menu.node.isDirectory ? menu.node.path : dirnameOf(menu.node.path)))}
          >
            <ListItemIcon>
              <TerminalOutlined fontSize="small" />
            </ListItemIcon>
            <ListItemText>{t('terminal.openHere')}</ListItemText>
          </MuiMenuItem>
        )}
        {menu && selectedPaths.length <= 1 && AGENT_KINDS.map((kind) => (
          <MuiMenuItem
            key={kind}
            onClick={() => runFromMenu(() => terminalStore.askAgent(kind, menu.node.isDirectory ? menu.node.path : dirnameOf(menu.node.path)))}
          >
            <ListItemIcon>
              <AgentIcon kind={kind} size={20} />
            </ListItemIcon>
            <ListItemText>{t('claude.openHere', { name: AGENTS[kind].name })}</ListItemText>
          </MuiMenuItem>
        ))}
        {singleFile && (
          <MuiMenuItem onClick={() => runFromMenu(() => onRenameRequest?.(singleFile.path))}>
            <ListItemIcon>
              <DriveFileRenameOutline fontSize="small" />
            </ListItemIcon>
            <ListItemText>{t('folderTree.rename')}</ListItemText>
          </MuiMenuItem>
        )}
        {singleFile && (
          <MuiMenuItem onClick={() => runFromMenu(() => onRevealRequest?.(singleFile.path))}>
            <ListItemIcon>
              <FolderOpen fontSize="small" />
            </ListItemIcon>
            <ListItemText>{t(getRevealMenuLabelKey())}</ListItemText>
          </MuiMenuItem>
        )}
        {onDeleteRequest && (
          <MuiMenuItem onClick={() => runFromMenu(() => onDeleteRequest(topmostPaths(selectedPaths)))}>
            <ListItemIcon>
              <DeleteOutline fontSize="small" />
            </ListItemIcon>
            <ListItemText>
              {t('folderTree.delete')}
              {selectedPaths.length > 1 && ` (${selectedPaths.length})`}
            </ListItemText>
          </MuiMenuItem>
        )}
      </Menu>
    </Box>
  );
};

export default FolderTreePanel;
