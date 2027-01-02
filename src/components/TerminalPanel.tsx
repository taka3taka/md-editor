import React, { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Box, Button, IconButton, Menu, MenuItem, Tooltip, useTheme } from '@mui/material';
import { Add, CalendarTodayOutlined, KeyboardArrowDown, KeyboardArrowRight, VerticalSplit, HorizontalSplit, Terminal as TerminalIcon, DeleteOutline, GridView, EditOutlined, CreateNewFolderOutlined, FolderOutlined, LabelOutlined, PhoneIphone, SmartToyOutlined, StickyNote2Outlined, SwapHoriz, UnfoldLess, UnfoldMore } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import TerminalView from './TerminalView';
import { DEFAULT_TERMINAL } from '../utils/terminalTheme';
import AgentLaunchDialog from './AgentLaunchDialog';
import AgentMenuButton, { AgentIcon } from './AgentMenu';
import BotMenuButton from './bots/BotMenu';
import CreateButton from './CreateButton';
import PanelToggle from './PanelToggle';
import TipButton from './TipButton';
import Spinner from './Spinner';
import { PANEL_ROW_SX } from '../constants/layout';
import TerminalCloseDialog from './TerminalCloseDialog';
import TerminalImportDialog from './TerminalImportDialog';
import { useLinked } from '../api/linksApi';
import { openProjectNote, useProjectNotes } from '../api/projectNotesApi';
import { AGENTS } from '../utils/agents';
import { botStore, useBotState } from '../utils/botStore';
import { SPLITS, isOnLeft, isScreenShown, reachesHeader, splitLayout, terminalStore, useTerminalState, type TerminalTab } from '../utils/terminalStore';
import { GROUPINGS, folderName, groupTabs, type TerminalGroup, type TerminalGrouping, BOTS_ID, formatUpdated, latestFirst, minuteOf } from '../utils/terminalGroups';

/** Size along the resizable side: height at the bottom, width on the right. */
const SIZES = {
  bottom: { key: 'mdviewer.terminalHeight', initial: 260, min: 120 },
  right: { key: 'mdviewer.terminalWidth', initial: 480, min: 280 },
};
/** Added on the left, where the window buttons take a part of the heading. */
const LEFT_EXTRA = 90;
/** Room always left for the editor while dragging. */
const EDITOR_RESERVE = 240;

/** Width of the terminal list on the right edge of the panel. */
const LIST = { key: 'mdviewer.terminalListWidth', initial: 200, min: 80 };
/** Room always left for the terminals while dragging the list wider. */
const TERMINAL_RESERVE = 160;

const useColors = () => useTheme().palette.terminal ?? DEFAULT_TERMINAL;

const storedSize = (position: keyof typeof SIZES) =>
  Number(localStorage.getItem(SIZES[position].key)) || SIZES[position].initial;

const kindName = (tab: TerminalTab, shellName: string) => (tab.agent ? AGENTS[tab.agent.kind].name : shellName);
const tabName = (tab: TerminalTab, shellName: string, title?: string) =>
  tab.agent?.name || title || folderName(tab.cwd) || kindName(tab, shellName);

/** The name of a terminal and what else tells it apart, without repeating the heading of its group. */
const rowTexts = (tab: TerminalTab, shellName: string, title: string | undefined, groupBy: TerminalGrouping) => {
  const kind = kindName(tab, shellName);
  // The folder of a bot only repeats which bot it is
  const folder = groupBy === 'cwd' || tab.agent?.bot ? undefined : folderName(tab.cwd);
  const name = tab.agent?.name || title || folder || kind;
  return { name, details: [kind, folder, tab.agent?.model].filter((text) => text && text !== name).join(' · ') };
};

/** What runs in a terminal; a spinner in the same color takes its place while it works. */
const TabIcon: React.FC<{ tab: TerminalTab; size?: number; busy?: boolean }> = ({ tab, size = 14, busy }) => {
  const { t } = useTranslation();
  if (busy) return <Spinner size={size} color={tab.agent && AGENTS[tab.agent.kind].color} label={t('terminal.busy')} />;
  return tab.agent
    ? <AgentIcon kind={tab.agent.kind} size={size} title={AGENTS[tab.agent.kind].name} />
    : <TerminalIcon sx={{ fontSize: size, opacity: 0.8 }} />;
};

const groupingKey = (prefix: 'groupBy' | 'ungrouped', by: TerminalGrouping) => prefix + by[0].toUpperCase() + by.slice(1);

const dayLabel = (day: string, t: (key: string) => string, language: string) => {
  if (!/^\d/.test(day)) return day && t(`terminal.days.${day}`);
  const [year, month, date] = day.split('-').map(Number);
  return new Date(year, month - 1, date).toLocaleDateString(language, { month: 'numeric', day: 'numeric', weekday: 'short' });
};

/** Chooses what the terminal list is grouped by. */
const GroupingButton: React.FC<{ groupBy: TerminalGrouping }> = ({ groupBy }) => {
  const { t } = useTranslation();
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  return (
    <>
      <Tooltip title={t('terminal.groupBy')}>
        <Button
          size="small"
          color="inherit"
          aria-label={t('terminal.groupBy')}
          aria-haspopup="menu"
          onClick={(e) => setMenu(e.currentTarget)}
          endIcon={<KeyboardArrowDown />}
          sx={{ flex: 1, minWidth: 0, justifyContent: 'flex-start', px: 0.5, py: '1px', fontSize: '0.75rem', fontWeight: 400, textTransform: 'none', '& .MuiButton-endIcon': { ml: 0, mr: 0 }, '& .MuiSvgIcon-root': { fontSize: '16px !important' } }}
        >
          <Box component="span" sx={{ minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{t(`terminal.${groupingKey('groupBy', groupBy)}`)}</Box>
        </Button>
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

/** Opens or folds all groups of the terminal list. */
const FoldButtons: React.FC<{ ids: string[]; folded: string[] }> = ({ ids, folded }) => {
  const { t } = useTranslation();
  const count = ids.filter((id) => folded.includes(id)).length;
  return ([['terminal.openGroups', UnfoldMore, false, count === 0], ['terminal.foldGroups', UnfoldLess, true, count === ids.length]] as const).map(([label, Icon, fold, disabled]) => (
    <Tooltip key={label} title={t(label)}>
      {/* A disabled button tells nothing about the mouse */}
      <span>
        <IconButton size="small" color="inherit" aria-label={t(label)} disabled={disabled} onClick={() => terminalStore.foldGroups(ids, fold)}>
          <Icon sx={{ fontSize: 18 }} />
        </IconButton>
      </span>
    </Tooltip>
  ));
};

/** A folder in the heading of the panel. Short of room it loses its beginning, as the end tells it apart. */
const HeadingDir: React.FC<{ label: string; icon: typeof FolderOutlined; dir: string }> = ({ label, icon: Icon, dir }) => (
  <Tooltip title={`${label}: ${dir}`}>
    <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, minWidth: 0, whiteSpace: 'nowrap' }}>
      <Icon titleAccess={label} sx={{ fontSize: 15, opacity: 0.7 }} />
      <Box component="span" sx={{ minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', direction: 'rtl' }}><bdi dir="ltr">{dir}</bdi></Box>
    </Box>
  </Tooltip>
);

/** A heading in the terminal list that folds the terminals below it. */
const GroupSection: React.FC<{
  group: TerminalGroup; label: string; folded: boolean; active: boolean; busy: boolean; groupBy: TerminalGrouping; count?: number; children: React.ReactNode;
}> = ({ group, label, folded, active, busy, groupBy, count = group.items.length, children }) => {
  const colors = useColors();
  const { t } = useTranslation();
  const GroupIcon = group.bots ? SmartToyOutlined : groupBy === 'project' ? LabelOutlined : groupBy === 'date' ? CalendarTodayOutlined : FolderOutlined;
  return (
    <Box role="presentation" sx={{ '& + &': { borderTop: `1px solid ${colors.line}` }, pb: folded ? 0 : 0.5 }}>
      <Box
        role="button"
        tabIndex={0}
        aria-expanded={!folded}
        title={group.title || label}
        onClick={() => terminalStore.toggleGroup(group.id)}
        onKeyDown={(e) => { if (e.key === 'Enter') terminalStore.toggleGroup(group.id); }}
        sx={{
          // Stays in view above the terminals it belongs to
          position: 'sticky', top: 0, zIndex: 1, bgcolor: colors.screen.background,
          display: 'flex', alignItems: 'center', gap: 0.5, pl: 0.5, pr: 1, minHeight: 28, cursor: 'pointer',
          fontSize: '0.75rem', fontWeight: 600,
          // Folded away, the terminal on screen is still marked here
          boxShadow: folded && active ? (theme) => `inset 2px 0 0 ${theme.palette.primary.main}` : 'none',
          '&:hover': { bgcolor: colors.hover },
        }}
      >
        {folded ? <KeyboardArrowRight sx={{ fontSize: 16, opacity: 0.7 }} /> : <KeyboardArrowDown sx={{ fontSize: 16, opacity: 0.7 }} />}
        <GroupIcon sx={{ fontSize: 14, opacity: 0.7 }} />
        <Box component="span" sx={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{label}</Box>
        {folded && busy && <Spinner size={12} label={t('terminal.busy')} />}
        <Box component="span" sx={{ opacity: 0.6, fontWeight: 400 }}>{count}</Box>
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

/** The terminal list, made wider or narrower by dragging the edge towards the terminals. What is `below` stays in view. */
const TerminalList: React.FC<{
  children: React.ReactNode;
  toolbar: React.ReactNode;
  below?: React.ReactNode;
  onLeft: boolean;
  width: number;
  setWidth: (width: number) => void;
  /** Without the terminals: as wide as it is, or as the window. */
  alone: 'narrow' | 'wide' | null;
}> = ({ children, toolbar, below, onLeft, width, setWidth, alone }) => {
  const colors = useColors();
  const listRef = useRef<HTMLDivElement>(null);

  const startResize = (event: React.MouseEvent) => {
    const start = event.clientX;
    // The panel may have become too narrow for the stored width, so start from what is shown
    const from = listRef.current?.offsetWidth || width;
    let next = from;
    trackDrag(event, (ev) => {
      const room = alone ? window.innerWidth / 2 : (listRef.current?.parentElement?.clientWidth ?? 0) - TERMINAL_RESERVE;
      const max = Math.max(LIST.min, room);
      next = Math.min(max, Math.max(LIST.min, from + (ev.clientX - start) * (onLeft ? 1 : -1)));
      setWidth(next);
    }, () => localStorage.setItem(LIST.key, String(next)));
  };

  return (
    <Box ref={listRef} sx={{ width: alone === 'wide' ? '100%' : width, maxWidth: alone ? undefined : `max(${LIST.min}px, calc(100% - ${TERMINAL_RESERVE}px))`, flexShrink: 0, display: 'flex', flexDirection: onLeft ? 'row-reverse' : 'row' }}>
      <Box
        data-testid="terminal-list-resize-handle"
        onMouseDown={startResize}
        sx={{ width: 4, display: alone === 'wide' ? 'none' : 'block', flexShrink: 0, cursor: 'col-resize', bgcolor: colors.line, '&:hover': { bgcolor: 'primary.main' } }}
      />
      <Box sx={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column' }}>
        {toolbar}
        <Box role="tablist" aria-orientation="vertical" sx={{ flex: 1, minHeight: 0, overflowY: 'auto' }}>
          {children}
        </Box>
        {below && <Box data-testid="terminal-list-below" sx={{ flexShrink: 0, maxHeight: '50%', overflowY: 'auto', borderTop: `2px solid ${colors.line}` }}>{below}</Box>}
      </Box>
    </Box>
  );
};

/** Gives the keyboard to the terminal in front, unless something else is being typed into. */
export const focusTerminal = () => {
  const typing = document.activeElement?.closest('input, textarea, [contenteditable]');
  if (typing && !typing.closest('.monaco-editor')) return;
  if (document.querySelector('[role="dialog"]')) return;
  const input = document.querySelector<HTMLElement>('.terminal-panel [data-active] textarea');
  if (input?.offsetParent) input.focus();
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
  const { t, i18n } = useTranslation();
  const state = useTerminalState();
  const { position, split, visible, tabs, activeKey, viewerHidden, listHidden, groupBy, folded, activity } = state;
  // With the file view hidden the panel is wide, so split like the bottom one
  const layout = splitLayout(viewerHidden ? { ...state, position: 'bottom' } : state);
  const [splitMenu, setSplitMenu] = useState<HTMLElement | null>(null);
  const right = position === 'right';
  const onLeft = isOnLeft(state);
  const groups = groupBy === 'none' ? [] : groupTabs(tabs, groupBy).filter((group) => !group.bots);
  const { bots = [] } = useBotState();
  const botTabs = latestFirst(tabs).filter(({ tab }) => tab.agent?.bot);
  const notes = useProjectNotes(tabs);
  const notesLinked = useLinked('notes');
  const noteLabel = t(notesLinked ? 'terminal.note' : 'links.neededForNotes');
  const closedBots = bots.filter(({ id }) => !botTabs.some(({ tab }) => tab.agent?.bot === id));
  const [sizes, setSizes] = useState(() => ({ bottom: storedSize('bottom'), right: storedSize('right') }));
  const size = sizes[position];
  const active = tabs.find((tab) => tab.key === activeKey);
  // Gone by itself when the terminal ends while asked about
  const [closing, setClosing] = useState<number | null>(null);
  const closingTab = tabs.find((tab) => tab.key === closing);
  const addedDir = active?.agent?.addDirs.split('\n').map((dir) => dir.trim()).find(Boolean);
  const panelRef = useRef<HTMLDivElement>(null);
  const shown = visible && !hidden;
  const screenShown = isScreenShown(state) && !hidden;
  const [listWidth, setListWidth] = useState(() => Number(localStorage.getItem(LIST.key)) || LIST.initial);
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
    const { key } = SIZES[position];
    const min = SIZES[position].min + (onLeft ? LEFT_EXTRA : 0);
    let next = size;
    trackDrag(event, (ev) => {
      // Measured on the area shared with the editor, so the folder panel is not counted
      const area = panelRef.current?.parentElement;
      // On the left that element has no box of its own, see AppContent
      const files = panelRef.current?.previousElementSibling as HTMLElement | null;
      const room = onLeft ? size + (files?.offsetWidth ?? 0) : right ? area?.clientWidth : area?.clientHeight;
      const max = Math.max(min, (room ?? 0) - EDITOR_RESERVE);
      const moved = (right ? ev.clientX : ev.clientY) - start;
      next = Math.min(max, Math.max(min, size + (onLeft ? moved : -moved)));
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

  const listRow = (tab: TerminalTab, index: number) => {
    const { busy, title, phone } = activity[tab.key] ?? {};
    const { name, details } = rowTexts(tab, shellName, title, groupBy);
    const time = minuteOf(tab);
    const selected = tab.key === activeKey;
    return (
    <Box
      key={tab.key}
      role="tab"
      tabIndex={0}
      aria-selected={selected}
      aria-busy={Boolean(busy)}
      title={[name, details, tab.cwd, time > 0 && `${t('terminal.updated')}: ${new Date(time).toLocaleString()}`].filter(Boolean).join('\n')}
      onClick={() => pick(tab.key, index)}
      onKeyDown={(e) => { if (e.key === 'Enter') pick(tab.key, index); }}
      sx={{
        display: 'flex', alignItems: 'center', gap: 1, mx: 0.5, my: '1px', pl: groupBy === 'none' ? 1 : 1.5, pr: 0.5, minHeight: details || time ? 38 : 28, cursor: 'pointer',
        borderRadius: '4px',
        boxShadow: selected ? (theme) => `inset 2px 0 0 ${theme.palette.primary.main}` : 'none',
        bgcolor: selected ? colors.active : 'transparent',
        '&:hover': { bgcolor: selected ? colors.active : colors.hover },
        // Leaves the room to the names of the other terminals
        '&:not(:hover, :focus-within) .terminal-action': { display: 'none' },
      }}
    >
      <TabIcon tab={tab} busy={busy} />
      <Box sx={{ flex: 1, minWidth: 0, '& > div': { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' } }}>
        <Box sx={{ fontSize: '0.75rem', lineHeight: 1.4, fontWeight: selected ? 600 : 400 }}>{name}</Box>
        {(details || time > 0) && (
          <Box sx={{ display: 'flex', gap: 1, fontSize: '0.6875rem', lineHeight: 1.3, opacity: 0.6 }}>
            <Box component="span" sx={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis' }}>{details}</Box>
            {time > 0 && <Box component="time" dateTime={new Date(time).toISOString()} sx={{ flexShrink: 0, fontSize: '0.625rem', fontVariantNumeric: 'tabular-nums' }}>{formatUpdated(time)}</Box>}
          </Box>
        )}
      </Box>
      {phone && <PhoneIphone titleAccess={t('terminal.phone')} sx={{ fontSize: 14, color: 'primary.main' }} />}
      {notes[tab.key] && (
        <TipButton
          className="terminal-action"
          size="small"
          color="inherit"
          label={noteLabel}
          disabled={!notesLinked}
          onClick={(e) => { e.stopPropagation(); void openProjectNote(notes[tab.key]); }}
          onKeyDown={(e) => e.stopPropagation()}
          sx={{ p: 0.25, opacity: 0.6, '&:hover': { opacity: 1 } }}
        >
          <StickyNote2Outlined sx={{ fontSize: 14 }} />
        </TipButton>
      )}
      {tab.agent && (
        <TipButton
          className="terminal-action"
          size="small"
          color="inherit"
          label={t('claude.edit')}
          onClick={(e) => { e.stopPropagation(); if (tab.agent?.bot) botStore.ask(tab.agent.bot); else terminalStore.editAgent(tab.key); }}
          onKeyDown={(e) => e.stopPropagation()}
          sx={{ p: 0.25, opacity: 0.6, '&:hover': { opacity: 1 } }}
        >
          <EditOutlined sx={{ fontSize: 14 }} />
        </TipButton>
      )}
      <TipButton
        className="terminal-action"
        size="small"
        color="inherit"
        label={t('terminal.close')}
        onClick={(e) => { e.stopPropagation(); setClosing(tab.key); }}
        onKeyDown={(e) => e.stopPropagation()}
        sx={{ p: 0.25, ml: 0.5, opacity: 0.6, '&:hover': { opacity: 1, color: 'error.main' } }}
      >
        <DeleteOutline sx={{ fontSize: 14 }} />
      </TipButton>
      {/* Told apart by number when split */}
      <Box component="span" sx={{ fontSize: '0.6875rem', opacity: 0.5, minWidth: 12, textAlign: 'right', pr: 0.5 }}>{index + 1}</Box>
    </Box>
    );
  };

  // Where the list would be
  const listBack = listHidden && <PanelToggle label={t('terminal.showList')} open={false} side={onLeft ? 'left' : 'right'} onClick={() => terminalStore.toggleList()} />;
  const inHeader = Boolean(headerSlot) && shown && reachesHeader(state);
  const screenSide = onLeft ? 'left' : right ? 'right' : 'down';
  const heading = !screenShown ? (
    <Box data-testid="terminal-heading" sx={{ display: 'flex', alignItems: 'center', justifyContent: onLeft ? 'flex-start' : 'flex-end', px: 1, boxSizing: 'border-box', ...(inHeader ? { width: onLeft ? `calc(${listWidth}px - var(--header-start, 0px))` : listWidth, [onLeft ? 'borderRight' : 'borderLeft']: '1px solid', borderColor: 'divider' } : { borderBottom: `1px solid ${colors.line}`, minHeight: 28 }) }}>
      <PanelToggle label={t('terminal.toggle')} open={false} side={screenSide} half onClick={() => terminalStore.toggle()} />
    </Box>
  ) : (
    <Box
      data-testid="terminal-heading"
      sx={{
        display: 'flex', alignItems: 'center', px: 1, minWidth: 0,
        ...(inHeader
          // As wide as the panel below
          ? {
            // On the left the window buttons take a part of it
            ...(viewerHidden ? { flex: 1 } : { width: onLeft ? `calc(${size}px - var(--header-start, 0px))` : size, boxSizing: 'border-box' }),
            [onLeft ? 'borderRight' : 'borderLeft']: '1px solid', borderColor: 'divider',
          }
          : { borderBottom: `1px solid ${colors.line}`, minHeight: 28 }),
      }}
    >
      {onLeft && listBack}
      <Box sx={{ flex: 1, minWidth: 0, display: 'flex', alignItems: 'center', gap: 1.5, fontSize: '0.75rem' }}>
        {active?.cwd ? <HeadingDir label={t('terminal.startDir')} icon={FolderOutlined} dir={active.cwd} /> : t('terminal.title')}
        {addedDir && <HeadingDir label={t('terminal.addedDir')} icon={CreateNewFolderOutlined} dir={addedDir} />}
        {active && notes[active.key] && (
          <TipButton label={noteLabel} disabled={!notesLinked} color="inherit" sx={{ p: 0.25, my: -0.25 }} onClick={() => void openProjectNote(notes[active.key])}>
            <StickyNote2Outlined sx={{ fontSize: 16 }} />
          </TipButton>
        )}
      </Box>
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
      {right && (
        <Tooltip title={t('terminal.swap')}>
          <IconButton size="small" color="inherit" aria-label={t('terminal.swap')} onClick={() => terminalStore.swap()}>
            <SwapHoriz fontSize="small" />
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
      {!onLeft && listBack}
      <PanelToggle label={t('terminal.hide')} open side={screenSide} half onClick={() => terminalStore.toggle()} />
    </Box>
  );

  const listToolbar = (
    <>
      {/* To start something new */}
      <Box role="toolbar" aria-label={t('terminal.new')} sx={{ ...PANEL_ROW_SX, flexWrap: 'wrap', gap: 0.5, borderBottom: `1px solid ${colors.line}` }}>
        <Tooltip title={t('terminal.new')}>
          <IconButton size="small" color="inherit" aria-label={t('terminal.new')} onClick={() => terminalStore.open()}>
            <Add fontSize="small" />
          </IconButton>
        </Tooltip>
        <AgentMenuButton size="small" />
        <CreateButton size="small" />
        <BotMenuButton size="small" />
        <Box sx={{ flex: 1 }} />
        <PanelToggle label={t('terminal.hideList')} open side={onLeft ? 'left' : 'right'} onClick={() => terminalStore.toggleList()} />
      </Box>
      {/* How the list is arranged */}
      <Box role="toolbar" aria-label={t('terminal.groupBy')} sx={{ ...PANEL_ROW_SX, px: 0.5, borderBottom: `1px solid ${colors.line}` }}>
        <GroupingButton groupBy={groupBy} />
        {groups.length > 0 && <FoldButtons ids={groups.map((group) => group.id)} folded={folded} />}
      </Box>
    </>
  );

  if (!hasTabs) return <><AgentLaunchDialog /><TerminalImportDialog /></>;

  return (
    <>
    <AgentLaunchDialog />
    <TerminalImportDialog />
    <TerminalCloseDialog
      terminal={closingTab ? {
        name: tabName(closingTab, shellName, activity[closingTab.key]?.title),
        agent: Boolean(closingTab.agent),
        busy: Boolean(activity[closingTab.key]?.busy),
      } : null}
      onCancel={() => setClosing(null)}
      onConfirm={() => { if (closing !== null) terminalStore.close(closing); setClosing(null); }}
    />
    {inHeader && headerSlot && createPortal(heading, headerSlot)}
    <Box
      ref={panelRef}
      className="terminal-panel"
      sx={{
        display: shown ? 'flex' : 'none',
        flexDirection: onLeft ? 'row-reverse' : right ? 'row' : 'column',
        order: onLeft ? -1 : 0,
        ...(viewerHidden
          ? { flex: 1, minWidth: 0, minHeight: 0 }
          : { ...(!right ? { height: size } : screenShown ? { width: size } : {}), flexShrink: 0 }),
        bgcolor: colors.screen.background,
        color: '#d4d4d4',
      }}
    >
      <Box
        data-testid="terminal-resize-handle"
        onMouseDown={startResize}
        sx={{
          ...(right ? { width: 4, cursor: 'col-resize' } : { height: 4, cursor: 'row-resize' }),
          // The list alone has an edge of its own
          display: viewerHidden || (right && !screenShown) ? 'none' : 'block',
          flexShrink: 0,
          bgcolor: 'divider',
          '&:hover': { bgcolor: 'primary.main' },
        }}
      />
      <Box sx={{ display: 'flex', flexDirection: 'column', flex: 1, minWidth: 0, minHeight: 0 }}>
      {!inHeader && heading}
      {/* The list is on the outside */}
      <Box sx={{ flex: 1, display: 'flex', flexDirection: onLeft ? 'row-reverse' : 'row', minHeight: 0 }}>
        {/* One cell per terminal. Splitting only restyles the cells, so the shells keep running. */}
        <Box
          sx={{
            flex: 1, minWidth: 0, position: 'relative', overflow: 'hidden', display: screenShown ? 'grid' : 'none',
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
                data-active={isActive || undefined}
                onMouseDown={() => { if (!isActive) terminalStore.select(tab.key); }}
                sx={{
                  bgcolor: colors.screen.background, minWidth: 0, minHeight: 0, display: 'flex', flexDirection: 'column',
                  ...(inGrid ? { position: 'relative' } : { position: 'absolute', inset: 0, visibility: 'hidden' }),
                }}
              >
                {split > 1 && (
                  <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, px: 1, fontSize: '0.7rem', lineHeight: '18px', flexShrink: 0, borderTop: 2, borderColor: marked ? 'primary.main' : 'transparent', opacity: marked ? 1 : 0.6 }}>
                    <TabIcon tab={tab} size={12} busy={activity[tab.key]?.busy} />
                    {index + 1}: {tabName(tab, shellName, activity[tab.key]?.title)}
                  </Box>
                )}
                <Box sx={{ flex: 1, position: 'relative', minHeight: 0, overflow: 'hidden' }}>
                  <TerminalView
                    cwd={tab.cwd}
                    agent={tab.agent}
                    updated={tab.updated}
                    onUpdated={(time) => terminalStore.setUpdated(tab.key, time)}
                    visible={screenShown && inGrid}
                    focused={screenShown && isActive}
                    onExit={() => terminalStore.close(tab.key)}
                    onSession={(id) => terminalStore.setSession(tab.key, id)}
                    onActivity={(change) => terminalStore.setActivity(tab.key, change)}
                  />
                </Box>
              </Box>
            );
          })}
        </Box>
        {!listHidden && <TerminalList
          toolbar={listToolbar}
          onLeft={onLeft}
          width={listWidth}
          setWidth={setListWidth}
          alone={screenShown ? null : right ? 'narrow' : 'wide'}
          below={botTabs.length + closedBots.length > 0 && (
            <GroupSection
              group={{ id: BOTS_ID, label: '', title: '', bots: true, items: botTabs }}
              count={botTabs.length + closedBots.length}
              label={t('bots.title')}
              folded={folded.includes(BOTS_ID)}
              active={botTabs.some(({ tab }) => tab.key === activeKey)}
              busy={botTabs.some(({ tab }) => activity[tab.key]?.busy)}
              groupBy={groupBy}
            >
              <Box role="tablist" aria-orientation="vertical" aria-label={t('bots.title')}>{botTabs.map(({ tab, index }) => listRow(tab, index))}</Box>
              {closedBots.map((bot) => (
                <Box
                  key={bot.id}
                  role="button"
                  tabIndex={0}
                  title={bot.name}
                  onClick={() => botStore.select(bot.id)}
                  onKeyDown={(e) => { if (e.key === 'Enter') botStore.select(bot.id); }}
                  sx={{ display: 'flex', alignItems: 'center', gap: 1, mx: 0.5, my: '1px', pl: 1.5, pr: 0.5, minHeight: 28, cursor: 'pointer', borderRadius: '4px', opacity: 0.6, '&:hover': { bgcolor: colors.hover, opacity: 1 } }}
                >
                  <AgentIcon kind={bot.agent} size={14} title={AGENTS[bot.agent].name} />
                  <Box sx={{ flex: 1, minWidth: 0, fontSize: '0.75rem', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{bot.name}</Box>
                </Box>
              ))}
            </GroupSection>
          )}
        >
          {groupBy === 'none' ? latestFirst(tabs).filter(({ tab }) => !tab.agent?.bot).map(({ tab, index }) => listRow(tab, index)) : groups.map((group) => (
            <GroupSection
              key={group.id}
              group={group}
              label={(groupBy === 'date' ? dayLabel(group.label, t, i18n.language) : group.label) || t(`terminal.${groupingKey('ungrouped', groupBy)}`)}
              folded={folded.includes(group.id)}
              active={group.items.some(({ tab }) => tab.key === activeKey)}
              busy={group.items.some(({ tab }) => activity[tab.key]?.busy)}
              groupBy={groupBy}
            >
              {group.items.map(({ tab, index }) => listRow(tab, index))}
            </GroupSection>
          ))}
        </TerminalList>}
      </Box>
      </Box>
    </Box>
    </>
  );
};

export default TerminalPanel;
