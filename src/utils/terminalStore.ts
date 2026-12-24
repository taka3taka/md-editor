import { useSyncExternalStore } from 'react';

/**
 * State of the terminal panel. A tiny store rather than props, because the
 * header button, the folder tree menu and the keyboard shortcut all drive it.
 */
export const MODELS = ['opus', 'sonnet', 'haiku', 'fable'] as const;
export const EFFORTS = ['low', 'medium', 'high', 'xhigh', 'max'] as const;
// Bypassing all permission checks is deliberately not offered.
export const PERMISSION_MODES = ['manual', 'acceptEdits', 'auto', 'plan', 'dontAsk'] as const;

export interface ClaudeOptions {
  name: string;
  model: string;
  effort: string;
  permissionMode: string;
  /** One folder per line. */
  addDirs: string;
  systemPrompt: string;
  extraArgs: string;
  /** Let the Claude app on a phone follow and steer the session. */
  remoteControl: boolean;
}

/** What it takes to bring a Claude Code terminal back. */
export interface ClaudeSession extends ClaudeOptions {
  uid: string;
  sessionId: string;
}

export interface TerminalTab {
  key: number;
  cwd?: string;
  claude?: ClaudeSession;
}

/** Marks what belongs to Claude Code (with a neutral icon, not the trademarked logo). */
export const CLAUDE_COLOR = '#d97757';

const OPTIONS_KEY = 'mdviewer.claudeOptions';
const SESSIONS_KEY = 'mdviewer.claudeTerminals';
const NO_OPTIONS: ClaudeOptions = {
  name: '', model: '', effort: '', permissionMode: '', addDirs: '', systemPrompt: '', extraArgs: '', remoteControl: false,
};

const readJson = <T,>(key: string, fallback: T): T => {
  try {
    return JSON.parse(localStorage.getItem(key) ?? '') as T;
  } catch {
    return fallback;
  }
};

export const loadClaudeOptions = (): ClaudeOptions => ({ ...NO_OPTIONS, ...readJson(OPTIONS_KEY, {}) });
export const saveClaudeOptions = (options: ClaudeOptions) => localStorage.setItem(OPTIONS_KEY, JSON.stringify(options));

export type TerminalPosition = 'bottom' | 'right';

/** Number of terminals shown side by side. */
export const SPLITS = [1, 2, 4, 6, 8] as const;
export type TerminalSplit = (typeof SPLITS)[number];

export interface TerminalState {
  split: TerminalSplit;
  position: TerminalPosition;
  visible: boolean;
  /** The file view is put away so the terminals get its space. */
  viewerHidden: boolean;
  tabs: TerminalTab[];
  activeKey: number | null;
  /** Open while the settings for a new Claude Code terminal are being chosen. */
  claudeDialog: { cwd?: string } | null;
}

const POSITION_KEY = 'mdviewer.terminalPosition';
const VIEWER_KEY = 'mdviewer.viewerHidden';
let nextKey = 1;

/** The state at startup: the Claude Code terminals left open last time come back. */
export const initialState = (): TerminalState => {
  const tabs: TerminalTab[] = readJson<Omit<TerminalTab, 'key'>[]>(SESSIONS_KEY, [])
    .filter((saved) => saved.claude)
    .map((saved) => ({ ...saved, key: nextKey++ }));
  return {
    position: localStorage.getItem(POSITION_KEY) === 'right' ? 'right' : 'bottom',
    split: 1,
    visible: tabs.length > 0,
    viewerHidden: tabs.length > 0 && localStorage.getItem(VIEWER_KEY) === 'true',
    tabs,
    activeKey: tabs[0]?.key ?? null,
    claudeDialog: null,
  };
};
let state: TerminalState = initialState();
let defaultCwd: string | undefined;
const listeners = new Set<() => void>();

const set = (next: TerminalState) => {
  if (next.tabs !== state.tabs) {
    const sessions = next.tabs.filter((tab) => tab.claude).map(({ cwd, claude }) => ({ cwd, claude }));
    localStorage.setItem(SESSIONS_KEY, JSON.stringify(sessions));
  }
  // Without the terminal there would be nothing left to look at
  const viewerHidden = next.visible && next.viewerHidden;
  if (viewerHidden !== state.viewerHidden) localStorage.setItem(VIEWER_KEY, String(viewerHidden));
  state = { ...next, viewerHidden };
  listeners.forEach((listener) => listener());
};

export const terminalStore = {
  get: () => state,
  subscribe(listener: () => void) {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  },
  /** Folder new terminals start in when none is given. */
  setDefaultCwd(cwd: string | undefined) {
    defaultCwd = cwd;
  },
  /** Show the panel with a new terminal. */
  open(cwd: string | undefined = defaultCwd) {
    const key = nextKey++;
    set({ ...state, visible: true, tabs: [...state.tabs, { key, cwd }], activeKey: key });
  },
  askClaude(cwd: string | undefined = defaultCwd) {
    set({ ...state, claudeDialog: { cwd } });
  },
  closeClaudeDialog() {
    set({ ...state, claudeDialog: null });
  },
  openClaude(cwd: string | undefined, options: ClaudeOptions) {
    const key = nextKey++;
    const claude = { ...options, uid: crypto.randomUUID(), sessionId: crypto.randomUUID() };
    set({ ...state, visible: true, tabs: [...state.tabs, { key, cwd, claude }], activeKey: key, claudeDialog: null });
  },
  /** Show or hide the panel; the first time also starts a terminal. */
  toggle() {
    if (!state.visible && state.tabs.length === 0) this.open();
    else set({ ...state, visible: !state.visible });
  },
  hide() {
    set({ ...state, visible: false });
  },
  setPosition(position: TerminalPosition) {
    localStorage.setItem(POSITION_KEY, position);
    set({ ...state, position });
  },
  setViewerHidden(viewerHidden: boolean) {
    if (viewerHidden !== state.viewerHidden) set({ ...state, viewerHidden });
  },
  /** Show `split` terminals at once, starting more shells if there are too few. */
  setSplit(split: TerminalSplit) {
    const added: TerminalTab[] = [];
    while (state.tabs.length + added.length < split) added.push({ key: nextKey++, cwd: defaultCwd });
    const tabs = [...state.tabs, ...added];
    set({ ...state, split, visible: true, tabs, activeKey: state.activeKey ?? tabs[0].key });
  },
  select(key: number) {
    set({ ...state, activeKey: key });
  },
  close(key: number) {
    const index = state.tabs.findIndex((tab) => tab.key === key);
    if (index < 0) return;
    const tabs = state.tabs.filter((tab) => tab.key !== key);
    const activeKey = state.activeKey === key
      ? tabs[Math.min(index, tabs.length - 1)]?.key ?? null
      : state.activeKey;
    set({ ...state, visible: state.visible && tabs.length > 0, tabs, activeKey });
  },
  reset() {
    set({ position: 'bottom', split: 1, visible: false, viewerHidden: false, tabs: [], activeKey: null, claudeDialog: null });
  },
};

export const useTerminalState = () => useSyncExternalStore(terminalStore.subscribe, terminalStore.get);

/**
 * The terminals on screen (the group of `split` holding the active one) and the
 * grid they fill. Wide areas get more columns, tall ones more rows.
 */
export const splitLayout = ({ tabs, activeKey, split, position }: TerminalState) => {
  const index = Math.max(0, tabs.findIndex((tab) => tab.key === activeKey));
  const start = index - (index % split);
  const count = Math.max(1, Math.min(split, tabs.length));
  const across = count <= 2 ? 1 : 2;
  const along = Math.ceil(count / across);
  return {
    keys: tabs.slice(start, start + split).map((tab) => tab.key),
    columns: position === 'bottom' ? along : across,
    rows: position === 'bottom' ? across : along,
  };
};
