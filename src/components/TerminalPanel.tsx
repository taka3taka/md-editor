import React, { useEffect, useRef, useState } from 'react';
import { Box, IconButton, Menu, MenuItem, Tooltip } from '@mui/material';
import { Add, KeyboardArrowDown, KeyboardArrowRight, VerticalSplit, HorizontalSplit, Terminal as TerminalIcon, DeleteOutline, GridView, AutoAwesome, OpenInFull, CloseFullscreen } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import TerminalView from './TerminalView';
import ClaudeLaunchDialog from './ClaudeLaunchDialog';
import { CLAUDE_COLOR, SPLITS, splitLayout, terminalStore, useTerminalState, type TerminalTab } from '../utils/terminalStore';

/** Size along the resizable side: height at the bottom, width on the right. */
const SIZES = {
  bottom: { key: 'mdviewer.terminalHeight', initial: 260, min: 120 },
  right: { key: 'mdviewer.terminalWidth', initial: 480, min: 240 },
};
/** Room always left for the editor while dragging. */
const EDITOR_RESERVE = 240;

/** Width of the terminal list on the right edge of the panel. */
const LIST_WIDTH = 140;

const storedSize = (position: keyof typeof SIZES) =>
  Number(localStorage.getItem(SIZES[position].key)) || SIZES[position].initial;

const folderName = (cwd?: string) => cwd?.split(/[\\/]/).filter(Boolean).pop();

const tabName = (tab: TerminalTab, shellName: string) =>
  tab.claude?.name || folderName(tab.cwd) || (tab.claude ? 'Claude Code' : shellName);
const TabIcon: React.FC<{ tab: TerminalTab; size?: number }> = ({ tab, size = 14 }) => tab.claude
  ? <AutoAwesome titleAccess="Claude Code" sx={{ fontSize: size, color: CLAUDE_COLOR }} />
  : <TerminalIcon sx={{ fontSize: size, opacity: 0.8 }} />;

/**
 * Panel holding the terminals, below or to the right of the editor. Hiding it keeps the shells running;
 * closing a tab ends its shell.
 */
const TerminalPanel: React.FC<{ hidden?: boolean }> = ({ hidden = false }) => {
  const { t } = useTranslation();
  const state = useTerminalState();
  const { position, split, visible, tabs, activeKey, viewerHidden } = state;
  // With the file view hidden the panel is wide, so split like the bottom one
  const layout = splitLayout(viewerHidden ? { ...state, position: 'bottom' } : state);
  const [splitMenu, setSplitMenu] = useState<HTMLElement | null>(null);
  const right = position === 'right';
  const [sizes, setSizes] = useState(() => ({ bottom: storedSize('bottom'), right: storedSize('right') }));
  const size = sizes[position];
  const active = tabs.find((tab) => tab.key === activeKey);
  const panelRef = useRef<HTMLDivElement>(null);
  const shown = visible && !hidden;
  const [shellName, setShellName] = useState('');

  useEffect(() => {
    void invoke<string>('terminal_shell_name').then(setShellName).catch(() => {});
  }, []);

  // Ctrl+` (Ctrl+@ on Japanese keyboards) shows or hides the panel
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.shiftKey || event.altKey) return;
      if (event.key !== '`' && event.key !== '@') return;
      event.preventDefault();
      event.stopPropagation();
      terminalStore.toggle();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, []);

  // Keys typed in the terminal must not trigger the app's shortcuts
  const hasTabs = tabs.length > 0;
  useEffect(() => {
    const panel = panelRef.current;
    if (!panel) return;
    const stop = (event: Event) => event.stopPropagation();
    panel.addEventListener('keydown', stop);
    return () => panel.removeEventListener('keydown', stop);
  }, [hasTabs]);

  const startResize = (event: React.MouseEvent) => {
    event.preventDefault();
    const start = right ? event.clientX : event.clientY;
    const { key, min } = SIZES[position];
    let next = size;
    // An iframe (HTML / Marp preview) would swallow the mouse events once the
    // pointer moves over it, so growing the panel would stop there.
    const frames = Array.from(document.querySelectorAll('iframe'));
    frames.forEach((frame) => { frame.style.pointerEvents = 'none'; });
    const onMove = (ev: MouseEvent) => {
      // Measured on the area shared with the editor, so the folder panel is not counted
      const area = panelRef.current?.parentElement;
      const max = Math.max(min, ((right ? area?.clientWidth : area?.clientHeight) ?? 0) - EDITOR_RESERVE);
      next = Math.min(max, Math.max(min, size + start - (right ? ev.clientX : ev.clientY)));
      setSizes((current) => ({ ...current, [position]: next }));
    };
    const onUp = () => {
      frames.forEach((frame) => { frame.style.pointerEvents = ''; });
      document.removeEventListener('mousemove', onMove);
      document.removeEventListener('mouseup', onUp);
      document.body.style.userSelect = '';
      localStorage.setItem(key, String(next));
    };
    document.body.style.userSelect = 'none';
    document.addEventListener('mousemove', onMove);
    document.addEventListener('mouseup', onUp);
  };

  // Also moves the keyboard there when the terminal was already the active one
  const pick = (key: number, index: number) => {
    terminalStore.select(key);
    setTimeout(() => {
      panelRef.current?.querySelectorAll('[data-testid="terminal-cell"]')[index]?.querySelector('textarea')?.focus();
    });
  };

  if (!hasTabs) return <ClaudeLaunchDialog />;

  return (
    <>
    <ClaudeLaunchDialog />
    <Box
      ref={panelRef}
      className="terminal-panel"
      sx={{
        display: shown ? 'flex' : 'none',
        flexDirection: right ? 'row' : 'column',
        ...(viewerHidden
          ? { flex: 1, minWidth: 0, minHeight: 0 }
          : { ...(right ? { width: size } : { height: size }), flexShrink: 0 }),
        bgcolor: '#1e1e1e',
        color: '#d4d4d4',
      }}
    >
      <Box
        data-testid="terminal-resize-handle"
        onMouseDown={startResize}
        sx={{
          ...(right ? { width: 4, cursor: 'col-resize' } : { height: 4, cursor: 'row-resize' }),
          display: viewerHidden ? 'none' : 'block',
          flexShrink: 0,
          bgcolor: 'divider',
          '&:hover': { bgcolor: 'primary.main' },
        }}
      />
      <Box sx={{ display: 'flex', flexDirection: 'column', flex: 1, minWidth: 0, minHeight: 0 }}>
      <Box sx={{ display: 'flex', alignItems: 'center', px: 1, borderBottom: '1px solid #333', minHeight: 28 }}>
        <Box sx={{ flex: 1, minWidth: 0, fontSize: '0.75rem', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
          {t('terminal.title')}
          {active?.cwd && <Box component="span" sx={{ ml: 1, opacity: 0.6 }}>{active.cwd}</Box>}
        </Box>
        <Tooltip title={t('claude.title')}>
          <IconButton size="small" color="inherit" aria-label={t('claude.title')} onClick={() => terminalStore.askClaude()}>
            <AutoAwesome sx={{ fontSize: 18, color: CLAUDE_COLOR }} />
          </IconButton>
        </Tooltip>
        <Tooltip title={t('terminal.split')}>
          <IconButton size="small" color="inherit" aria-label={t('terminal.split')} onClick={(e) => setSplitMenu(e.currentTarget)}>
            <GridView fontSize="small" />
          </IconButton>
        </Tooltip>
        <Menu anchorEl={splitMenu} open={Boolean(splitMenu)} onClose={() => setSplitMenu(null)}>
          {SPLITS.map((count) => (
            <MenuItem key={count} dense selected={count === split} onClick={() => { setSplitMenu(null); terminalStore.setSplit(count); }}>
              {count === 1 ? t('terminal.splitNone') : t('terminal.splitCount', { count })}
            </MenuItem>
          ))}
        </Menu>
        <Tooltip title={t('terminal.new')}>
          <IconButton size="small" color="inherit" onClick={() => terminalStore.open()}>
            <Add fontSize="small" />
          </IconButton>
        </Tooltip>
        <Tooltip title={t(viewerHidden ? 'terminal.showViewer' : 'terminal.hideViewer')}>
          <IconButton
            size="small"
            color="inherit"
            aria-label={t(viewerHidden ? 'terminal.showViewer' : 'terminal.hideViewer')}
            aria-pressed={viewerHidden}
            onClick={() => terminalStore.setViewerHidden(!viewerHidden)}
          >
            {viewerHidden ? <CloseFullscreen sx={{ fontSize: 16 }} /> : <OpenInFull sx={{ fontSize: 16 }} />}
          </IconButton>
        </Tooltip>
        <Tooltip title={t(right ? 'terminal.moveBottom' : 'terminal.moveRight')}>
          <IconButton
            size="small"
            color="inherit"
            aria-label={t(right ? 'terminal.moveBottom' : 'terminal.moveRight')}
            onClick={() => terminalStore.setPosition(right ? 'bottom' : 'right')}
          >
            {right ? <HorizontalSplit fontSize="small" /> : <VerticalSplit fontSize="small" />}
          </IconButton>
        </Tooltip>
        <Tooltip title={t('terminal.hide')}>
          <IconButton size="small" color="inherit" onClick={() => terminalStore.hide()}>
            {right ? <KeyboardArrowRight fontSize="small" /> : <KeyboardArrowDown fontSize="small" />}
          </IconButton>
        </Tooltip>
      </Box>
      <Box sx={{ flex: 1, display: 'flex', minHeight: 0 }}>
        {/* One cell per terminal. Splitting only restyles the cells, so the shells keep running. */}
        <Box
          sx={{
            flex: 1, minWidth: 0, position: 'relative', overflow: 'hidden', display: 'grid',
            gridTemplateColumns: `repeat(${layout.columns}, minmax(0, 1fr))`,
            gridTemplateRows: `repeat(${layout.rows}, minmax(0, 1fr))`,
            gap: '1px', bgcolor: '#444',
          }}
        >
          {tabs.map((tab, index) => {
            const inGrid = layout.keys.includes(tab.key);
            const isActive = tab.key === activeKey;
            const marked = split > 1 && isActive;
            return (
              <Box
                key={tab.key}
                data-testid="terminal-cell"
                onMouseDown={() => { if (!isActive) terminalStore.select(tab.key); }}
                sx={{
                  bgcolor: '#1e1e1e', minWidth: 0, minHeight: 0, display: 'flex', flexDirection: 'column',
                  ...(inGrid ? { position: 'relative' } : { position: 'absolute', inset: 0, visibility: 'hidden' }),
                }}
              >
                {split > 1 && (
                  <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, px: 1, fontSize: '0.7rem', lineHeight: '18px', flexShrink: 0, borderTop: 2, borderColor: marked ? 'primary.main' : 'transparent', opacity: marked ? 1 : 0.6 }}>
                    <TabIcon tab={tab} size={12} />
                    {index + 1}: {tabName(tab, shellName)}
                  </Box>
                )}
                <Box sx={{ flex: 1, position: 'relative', minHeight: 0, overflow: 'hidden' }}>
                  <TerminalView
                    cwd={tab.cwd}
                    claude={tab.claude}
                    visible={shown && inGrid}
                    focused={shown && isActive}
                    onExit={() => terminalStore.close(tab.key)}
                  />
                </Box>
              </Box>
            );
          })}
        </Box>
        <Box role="tablist" aria-orientation="vertical" sx={{ width: LIST_WIDTH, flexShrink: 0, overflowY: 'auto', borderLeft: '1px solid #333' }}>
          {tabs.map((tab, index) => (
            <Box
              key={tab.key}
              role="tab"
              tabIndex={0}
              aria-selected={tab.key === activeKey}
              title={tab.cwd}
              onClick={() => pick(tab.key, index)}
              onKeyDown={(e) => { if (e.key === 'Enter') pick(tab.key, index); }}
              sx={{
                display: 'flex', alignItems: 'center', gap: 0.75, pl: 1, pr: 0.5, minHeight: 26, cursor: 'pointer',
                fontSize: '0.75rem', borderLeft: 2,
                borderColor: tab.key === activeKey ? 'primary.main' : 'transparent',
                bgcolor: tab.key === activeKey ? '#37373d' : 'transparent',
                '&:hover': { bgcolor: tab.key === activeKey ? '#37373d' : '#2a2d2e' },
              }}
            >
              <TabIcon tab={tab} />
              <Box component="span" sx={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                {index + 1}: {tabName(tab, shellName)}
              </Box>
              <IconButton
                size="small"
                color="inherit"
                aria-label={t('terminal.close')}
                onClick={(e) => { e.stopPropagation(); terminalStore.close(tab.key); }}
                sx={{ p: 0.25, opacity: 0.6, '&:hover': { opacity: 1 } }}
              >
                <DeleteOutline sx={{ fontSize: 14 }} />
              </IconButton>
            </Box>
          ))}
        </Box>
      </Box>
      </Box>
    </Box>
    </>
  );
};

export default TerminalPanel;
