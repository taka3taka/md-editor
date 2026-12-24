import React, { useRef, useState } from 'react';
import {
  Box,
  Typography,
  IconButton,
  List,
  ListItemButton,
  ListItemIcon,
  ListItemText,
  Collapse,
  Button,
  CircularProgress,
  Menu,
  MenuItem as MuiMenuItem,
} from '@mui/material';
import {
  Close,
  Refresh,
  Folder,
  FolderOpen,
  FolderOff,
  InsertDriveFile,
  ExpandMore,
  ChevronRight,
  CreateNewFolder,
  DriveFileRenameOutline,
  ContentCopy,
  TerminalOutlined,
  AutoAwesome,
} from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { FolderTreeNode } from '../types/folderTree';
import { getRevealMenuLabelKey } from '../utils/revealInFileManager';
import { terminalStore } from '../utils/terminalStore';
import { dirnameOf } from '../utils/imagePathResolver';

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
  onClose?: () => void;
  onHeaderClick?: () => void;
  collapsed?: boolean;
  width?: number;
  onRenameRequest?: (filePath: string) => void;
  onRevealRequest?: (filePath: string) => void;
  onCopyPaths?: (paths: string[]) => void;
}

interface TreeNodeProps {
  node: FolderTreeNode;
  depth: number;
  activeFilePath?: string;
  selected: ReadonlySet<string>;
  onNodeClick: (node: FolderTreeNode, event: React.MouseEvent) => void;
  onNodeContextMenu: (node: FolderTreeNode, event: React.MouseEvent) => void;
}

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
}) => {
  const isActive = !node.isDirectory && activeFilePath && node.path === activeFilePath;

  return (
    <>
      <ListItemButton
        onClick={(e) => onNodeClick(node, e)}
        onContextMenu={(e) => onNodeContextMenu(node, e)}
        selected={selected.size > 0 ? selected.has(node.path) : !!isActive}
        aria-selected={selected.has(node.path)}
        sx={{
          pl: 1 + depth * 2,
          py: 0.25,
          minHeight: 28,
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
            {node.children.map((child) => (
              <TreeNode
                key={child.path}
                node={child}
                depth={depth + 1}
                activeFilePath={activeFilePath}
                selected={selected}
                onNodeClick={onNodeClick}
                onNodeContextMenu={onNodeContextMenu}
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
  onClose,
  onHeaderClick,
  collapsed = false,
  width = 280,
  onRenameRequest,
  onRevealRequest,
  onCopyPaths,
}) => {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const anchorRef = useRef<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; node: FolderTreeNode } | null>(null);

  // Click opens, Ctrl/Cmd+click adds or removes, Shift+click selects a range
  const handleNodeClick = (node: FolderTreeNode, event: React.MouseEvent) => {
    if (event.shiftKey && anchorRef.current) {
      const paths = visibleNodes(tree).map((n) => n.path);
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
      onToggleExpand(node.path);
    } else {
      onFileClick(node.path);
    }
  };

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
  const selectedPaths = visibleNodes(tree).map((n) => n.path).filter((path) => selected.has(path));
  const singleFile = menu && selectedPaths.length <= 1 && !menu.node.isDirectory ? menu.node : null;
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
        borderRight: 1,
        borderColor: 'divider',
        bgcolor: 'background.paper',
      }}
    >
      {/* Header */}
      <Box
        sx={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          px: 1.5,
          py: 1,
          borderBottom: collapsed ? 0 : 1,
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
              mr: 0.5,
              color: 'text.secondary',
              transform: collapsed ? 'rotate(-90deg)' : 'rotate(0deg)',
              transition: 'transform 0.2s',
            }}
          />
        )}
        <Typography variant="subtitle2" color="text.secondary" noWrap sx={{ flex: 1 }}>
          {rootFolderName || t('folderTree.explorer')}
        </Typography>
        <Box sx={{ display: 'flex', gap: 0.5 }} onClick={(e) => e.stopPropagation()}>
          {rootFolderName && !collapsed && (
            <>
              <IconButton size="small" onClick={onRefresh} title={t('folderTree.refresh')}>
                <Refresh fontSize="small" />
              </IconButton>
              <IconButton size="small" onClick={onCloseFolder} title={t('folderTree.closeFolder')}>
                <FolderOff fontSize="small" />
              </IconButton>
            </>
          )}
          {onClose && (
            <IconButton size="small" onClick={onClose}>
              <Close fontSize="small" />
            </IconButton>
          )}
        </Box>
      </Box>

      {/* Body */}
      {!collapsed && <Box sx={{ flex: 1, overflow: 'auto' }}>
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
        ) : tree.length === 0 ? (
          <Box sx={{ p: 2 }}>
            <Typography variant="body2" color="text.secondary">
              {t('folderTree.emptyFolder')}
            </Typography>
          </Box>
        ) : (
          <List dense disablePadding>
            {tree.map((node) => (
              <TreeNode
                key={node.path}
                node={node}
                depth={0}
                activeFilePath={activeFilePath}
                selected={selected}
                onNodeClick={handleNodeClick}
                onNodeContextMenu={handleNodeContextMenu}
              />
            ))}
          </List>
        )}
      </Box>}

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
        {menu && selectedPaths.length <= 1 && (
          <MuiMenuItem
            onClick={() => runFromMenu(() => terminalStore.askClaude(menu.node.isDirectory ? menu.node.path : dirnameOf(menu.node.path)))}
          >
            <ListItemIcon>
              <AutoAwesome fontSize="small" sx={{ color: '#d97757' }} />
            </ListItemIcon>
            <ListItemText>{t('claude.openHere')}</ListItemText>
          </MuiMenuItem>
        )}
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
      </Menu>
    </Box>
  );
};

export default FolderTreePanel;
