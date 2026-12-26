import React, { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Box, IconButton, Menu, MenuItem, Tooltip, useTheme } from '@mui/material';
import { Add, KeyboardArrowDown, KeyboardArrowRight, VerticalSplit, HorizontalSplit, Terminal as TerminalIcon, DeleteOutline, GridView, CloseFullscreen, AccountTreeOutlined, EditOutlined } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import TerminalView from './TerminalView';
import { DEFAULT_TERMINAL } from '../utils/terminalTheme';
import AgentLaunchDialog from './AgentLaunchDialog';
import AgentMenuButton, { AgentIcon } from './AgentMenu';
import { AGENTS } from '../utils/agents';
import { SPLITS, reachesHeader, splitLayout, terminalStore, useTerminalState, type TerminalTab } from '../utils/terminalStore';
import { GROUPINGS, folderName, groupTabs, type TerminalGroup, type TerminalGrouping } from '../utils/terminalGroups';

/** Size along the resizable side: height at the bottom, width on the right. */
const SIZES = {
  bottom: { key: 'mdviewer.terminalHeight', initial: 260, min: 120 },
  right: { key: 'mdviewer.terminalWidth', initial: 480, min: 240 },
};
/** Room always left for the editor while dragging. */
const EDITOR_RESERVE = 240;

/** Width of the terminal list on the right edge of the panel. */
const LIST = { key: 'mdviewer.terminalListWidth', initial: 140, min: 80 };
/** Room always left for the terminals while dragging the list wider. */
const TERMINAL_RESERVE = 160;

const useColors = () => useTheme().palette.terminal ?? DEFAULT_TERMINAL;

const storedSize = (position: keyof typeof SIZES) =>
  Number(localStorage.getItem(SIZES[position].key)) || SIZES[position].initial;

const tabName = (tab: TerminalTab, shellName: string) =>
  tab.agent?.name || folderName(tab.cwd) || (tab.agent ? AGENTS[tab.agent.kind].name : shellName);
const TabIcon: React.FC<{ tab: TerminalTab; size?: number }> = ({ tab, size = 14 }) => tab.agent
  ? <AgentIcon kind={tab.agent.kind} size={size} title={AGENTS[tab.agent.kind].name} />
  : <TerminalIcon sx={{ fontSize: size, opacity: 0.8 }} />;

const groupingKey = (prefix: 'groupBy' | 'ungrouped', by: TerminalGrouping) => prefix + by[0].toUpperCase() + by.slice(1);

/** Chooses what the terminal list is grouped by. */
const GroupingButton: React.FC<{ groupBy: TerminalGrouping }> = ({ groupBy }) => {
  const { t } = useTranslation();
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  return (
    <>
      <Tooltip title={t('terminal.groupBy')}>
        <IconButton size="small" color="inherit" aria-label={t('terminal.groupBy')} onClick={(e) => setMenu(e.currentTarget)}>
          <AccountTreeOutlined sx={{ fontSize: 18 }} />
        </IconButton>
      </Tooltip>
      <Menu anchorEl={menu} open={Boolean(menu)} onClose={() => setMenu(null)}>
        {GROUPINGS.map((by) => (
          <MenuItem key={by} dense selected={by === groupBy} onClick={() => { setMenu(null); terminalStore.setGroupBy(by); }}>
            {t(`terminal.${groupingKey('groupBy', by)}`)}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
};

/** A heading in the terminal list that folds the terminals below it. */
const GroupSection: React.FC<{
  group: TerminalGroup; label: string; folded: boolean; active: boolean; children: React.ReactNode;
}> = ({ group, label, folded, active, children }) => {
  const colors = useColors();
  return (
  <Box role="presentation">
    <Box
      role="button"
      tabIndex={0}
      aria-expanded={!folded}
      title={group.title || label}
      onClick={() => terminalStore.toggleGroup(group.id)}
      onKeyDown={(e) => { if (e.key === 'Enter') terminalStore.toggleGroup(group.id); }}
      sx={{
        display: 'flex', alignItems: 'center', gap: 0.25, pl: 0.25, pr: 1, minHeight: 24, cursor: 'pointer',
        fontSize: '0.75rem', fontWeight: 600, bgcolor: colors.list, borderLeft: 2,
        // Folded away, the terminal on screen is still marked here
        borderColor: folded && active ? 'primary.main' : 'transparent',
        '&:hover': { bgcolor: colors.hover },
      }}
    >
      {folded ? <KeyboardArrowRight sx={{ fontSize: 16 }} /> : <KeyboardArrowDown sx={{ fontSize: 16 }} />}
      <Box component="span" sx={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{label}</Box>
      <Box component="span" sx={{ opacity: 0.6, fontWeight: 400 }}>{group.items.length}</Box>
    </Box>
    {!folded && children}
  </Box>
  );
};

/** Follow the mouse until the button is released. */
const trackDrag = (event: React.MouseEvent, onMove: (ev: MouseEvent) => void, onEnd: () => void) => {
  event.preventDefault();
  // An iframe (HTML / Marp preview) would swallow the mouse events once the
  // pointer moves over it, so the drag would stop there.
  const frames = Array.from(document.querySelectorAll('iframe'));
  frames.forEach((frame) => { frame.style.pointerEvents = 'none'; });
  const onUp = () => {
    frames.forEach((frame) => { frame.style.pointerEvents = ''; });
    document.removeEventListener('mousemove', onMove);
    document.removeEventListener('mouseup', onUp);
    document.body.style.userSelect = '';
    onEnd();
  };
  document.body.style.userSelect = 'none';
  document.addEventListener('mousemove', onMove);
  document.addEventListener('mouseup', onUp);
};

/** The terminal list, made wider or narrower by dragging its left edge. */
const TerminalList: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const colors = useColors();
  const [width, setWidth] = useState(() => Number(localStorage.getItem(LIST.key)) || LIST.initial);
  const listRef = useRef<HTMLDivElement>(null);

  const startResize = (event: React.MouseEvent) => {
    const start = event.clientX;
    // The panel may have become too narrow for the stored width, so start from what is shown
    const from = listRef.current?.offsetWidth || width;
    let next = from;
    trackDrag(event, (ev) => {
      const max = Math.max(LIST.min, (listRef.current?.parentElement?.clientWidth ?? 0) - TERMINAL_RESERVE);
      next = Math.min(max, Math.max(LIST.min, from + start - ev.clientX));
      setWidth(next);
    }, () => localStorage.setItem(LIST.key, String(next)));
  };

  return (
    <Box ref={listRef} sx={{ width, maxWidth: `max(${LIST.min}px, calc(100% - ${TERMINAL_RESERVE}px))`, flexShrink: 0, display: 'flex' }}>
      <Box
        data-testid="terminal-list-resize-handle"
        onMouseDown={startResize}
        sx={{ width: 4, flexShrink: 0, cursor: 'col-resize', bgcolor: colors.line, '&:hover': { bgcolor: 'primary.main' } }}
      />
      <Box role="tablist" aria-orientation="vertical" sx={{ flex: 1, minWidth: 0, overflowY: 'auto' }}>
        {children}
      </Box>
    </Box>
  );
};

/**
 * Panel holding the terminals, below or to the right of the editor. Hiding it keeps the shells running;
 * closing a tab ends its shell.
 */
const TerminalPanel: React.FC<{
  hidden?: boolean;
  /** Where the header has room for the heading; used when the panel starts right below it. */
  headerSlot?: HTMLElement | null;
}> = ({ hidden = false, headerSlot }) => {
  const colors = useColors();
  const { t } = useTranslation();
  const state = useTerminalState();
  const { position, split, visible, tabs, activeKey, viewerHidden, groupBy, folded } = state;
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
    const start = right ? event.clientX : event.clientY;
    const { key, min } = SIZES[position];
    let next = size;
    trackDrag(event, (ev) => {
      // Measured on the area shared with the editor, so the folder panel is not counted
      const area = panelRef.current?.parentElement;
      const max = Math.max(min, ((right ? area?.clientWidth : area?.clientHeight) ?? 0) - EDITOR_RESERVE);
      next = Math.min(max, Math.max(min, size + start - (right ? ev.clientX : ev.clientY)));
      setSizes((current) => ({ ...current, [position]: next }));
    }, () => localStorage.setItem(key, String(next)));
  };

  // Also moves the keyboard there when the terminal was already the active one
  const pick = (key: number, index: number) => {
    terminalStore.select(key);
    setTimeout(() => {
      panelRef.current?.querySelectorAll('[data-testid="terminal-cell"]')[index]?.querySelector('textarea')?.focus();
    });
  };

  const listRow = (tab: TerminalTab, index: number) => (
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
        bgcolor: tab.key === activeKey ? colors.active : 'transparent',
        '&:hover': { bgcolor: tab.key === activeKey ? colors.active : colors.hover },
        // Leaves the room to the names of the other terminals
        '&:not(:hover, :focus-within, [aria-selected=true]) .terminal-edit': { display: 'none' },
      }}
    >
      <TabIcon tab={tab} />
      <Box component="span" sx={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
        {index + 1}: {tabName(tab, shellName)}
      </Box>
      {tab.agent && (
        <IconButton
          className="terminal-edit"
          size="small"
          color="inherit"
          aria-label={t('claude.edit')}
          title={t('claude.edit')}
          onClick={(e) => { e.stopPropagation(); terminalStore.editAgent(tab.key); }}
          onKeyDown={(e) => e.stopPropagation()}
          sx={{ p: 0.25, opacity: 0.6, '&:hover': { opacity: 1 } }}
        >
          <EditOutlined sx={{ fontSize: 14 }} />
        </IconButton>
      )}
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
  );

  const inHeader = Boolean(headerSlot) && shown && reachesHeader(state);
  const heading = (
    <Box
      data-testid="terminal-heading"
      sx={{
        display: 'flex', alignItems: 'center', px: 1, minWidth: 0,
        ...(inHeader
          // As wide as the panel below
          ? { ...(viewerHidden ? { flex: 1 } : { width: size, boxSizing: 'border-box' }), borderLeft: '1px solid', borderColor: 'divider' }
          : { borderBottom: `1px solid ${colors.line}`, minHeight: 28 }),
      }}
    >
      <Box sx={{ flex: 1, minWidth: 0, fontSize: '0.75rem', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
        {t('terminal.title')}
        {active?.cwd && <Box component="span" sx={{ ml: 1, opacity: 0.6 }}>{active.cwd}</Box>}
      </Box>
      <AgentMenuButton size="small" />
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
      <GroupingButton groupBy={groupBy} />
      <Tooltip title={t('terminal.new')}>
        <IconButton size="small" color="inherit" onClick={() => terminalStore.open()}>
          <Add fontSize="small" />
        </IconButton>
      </Tooltip>
      {/* Hiding it is up to the button above the file view */}
      {viewerHidden && (
        <Tooltip title={t('terminal.showViewer')}>
          <IconButton size="small" color="inherit" aria-label={t('terminal.showViewer')} onClick={() => terminalStore.setViewerHidden(false)}>
            <CloseFullscreen sx={{ fontSize: 16 }} />
          </IconButton>
        </Tooltip>
      )}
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
  );

  if (!hasTabs) return <AgentLaunchDialog />;

  return (
    <>
    <AgentLaunchDialog />
    {inHeader && headerSlot && createPortal(heading, headerSlot)}
    <Box
      ref={panelRef}
      className="terminal-panel"
      sx={{
        display: shown ? 'flex' : 'none',
        flexDirection: right ? 'row' : 'column',
        ...(viewerHidden
          ? { flex: 1, minWidth: 0, minHeight: 0 }
          : { ...(right ? { width: size } : { height: size }), flexShrink: 0 }),
        bgcolor: colors.screen.background,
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
      {!inHeader && heading}
      <Box sx={{ flex: 1, display: 'flex', minHeight: 0 }}>
        {/* One cell per terminal. Splitting only restyles the cells, so the shells keep running. */}
        <Box
          sx={{
            flex: 1, minWidth: 0, position: 'relative', overflow: 'hidden', display: 'grid',
            gridTemplateColumns: `repeat(${layout.columns}, minmax(0, 1fr))`,
            gridTemplateRows: `repeat(${layout.rows}, minmax(0, 1fr))`,
            gap: '1px', bgcolor: colors.gap,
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
                  bgcolor: colors.screen.background, minWidth: 0, minHeight: 0, display: 'flex', flexDirection: 'column',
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
                    agent={tab.agent}
                    visible={shown && inGrid}
                    focused={shown && isActive}
                    onExit={() => terminalStore.close(tab.key)}
                    onSession={(id) => terminalStore.setSession(tab.key, id)}
                  />
                </Box>
              </Box>
            );
          })}
        </Box>
        <TerminalList>
          {groupBy === 'none' ? tabs.map(listRow) : groupTabs(tabs, groupBy).map((group) => (
            <GroupSection
              key={group.id}
              group={group}
              label={group.label || t(`terminal.${groupingKey('ungrouped', groupBy)}`)}
              folded={folded.includes(group.id)}
              active={group.items.some(({ tab }) => tab.key === activeKey)}
            >
              {group.items.map(({ tab, index }) => listRow(tab, index))}
            </GroupSection>
          ))}
        </TerminalList>
      </Box>
      </Box>
    </Box>
    </>
  );
};

export default TerminalPanel;
