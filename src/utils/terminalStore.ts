import { useSyncExternalStore } from 'react';
import { GROUPINGS, groupId, type TerminalGrouping } from './terminalGroups';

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
  /** Groups the terminals in the list. */
  project: string;
  model: string;
  effort: string;
  permissionMode: string;
  /** One folder per line. */
  addDirs: string;
  /** Also load the CLAUDE.md files of those folders. */
  addDirsMemory: boolean;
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

/** A conversation Claude Code saved earlier. */
export interface SavedSession {
  id: string;
  title: string;
  /** Milliseconds since 1970. */
  modified: number;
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
const PROJECTS_KEY = 'mdviewer.claudeProjects';
const NO_OPTIONS: ClaudeOptions = {
  name: '', project: '', model: '', effort: '', permissionMode: '', addDirs: '', addDirsMemory: false, systemPrompt: '', extraArgs: '', remoteControl: false,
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

/** The settings of an open terminal. Ones saved by an older version lack the newer settings. */
export const claudeOptionsOf = (tab: TerminalTab): ClaudeOptions => ({ ...NO_OPTIONS, ...tab.claude });

/** The name and project only matter to this app; the rest is given to `claude` when it starts. */
export const needsRestart = (tab: TerminalTab, options: ClaudeOptions) => {
  const current = claudeOptionsOf(tab);
  return (Object.keys(NO_OPTIONS) as (keyof ClaudeOptions)[])
    .some((key) => key !== 'name' && key !== 'project' && current[key] !== options[key]);
};

/** Projects used so far, kept after their terminals are closed. */
export const loadProjects = () => readJson<string[]>(PROJECTS_KEY, []);
export const deleteProject = (name: string) =>
  localStorage.setItem(PROJECTS_KEY, JSON.stringify(loadProjects().filter((project) => project !== name)));
const rememberProject = (name: string) => {
  if (name) localStorage.setItem(PROJECTS_KEY, JSON.stringify([name, ...loadProjects().filter((project) => project !== name)]));
};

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
  groupBy: TerminalGrouping;
  /** Ids of the folded groups. */
  folded: string[];
  /** Open while the settings of a new Claude Code terminal, or of the open one in `tab`, are being chosen. */
  claudeDialog: { cwd?: string; tab?: TerminalTab } | null;
}

const POSITION_KEY = 'mdviewer.terminalPosition';
const VIEWER_KEY = 'mdviewer.viewerHidden';
const GROUP_KEY = 'mdviewer.terminalGroupBy';
/** Every terminal has a start folder, unlike a project. */
const DEFAULT_GROUPING: TerminalGrouping = 'cwd';
const FOLDED_KEY = 'mdviewer.terminalFoldedGroups';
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
    groupBy: GROUPINGS.find((by) => by === localStorage.getItem(GROUP_KEY)) ?? DEFAULT_GROUPING,
    folded: readJson<string[]>(FOLDED_KEY, []),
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
  if (next.folded !== state.folded) localStorage.setItem(FOLDED_KEY, JSON.stringify(next.folded));
  // Without the terminal there would be nothing left to look at
  const viewerHidden = next.visible && next.viewerHidden;
  if (viewerHidden !== state.viewerHidden) localStorage.setItem(VIEWER_KEY, String(viewerHidden));
  state = { ...next, viewerHidden };
  listeners.forEach((listener) => listener());
};

/** The folded groups without the one of `tab`, so that it can be seen in the list. */
const unfoldFor = (tab: TerminalTab) => {
  const id = groupId(tab, state.groupBy);
  return state.folded.includes(id) ? state.folded.filter((other) => other !== id) : state.folded;
};

const add = (tab: TerminalTab) =>
  set({ ...state, visible: true, tabs: [...state.tabs, tab], activeKey: tab.key, claudeDialog: null, folded: unfoldFor(tab) });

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
    add({ key: nextKey++, cwd });
  },
  askClaude(cwd: string | undefined = defaultCwd) {
    set({ ...state, claudeDialog: { cwd } });
  },
  editClaude(key: number) {
    const tab = state.tabs.find((other) => other.key === key);
    if (tab?.claude) set({ ...state, claudeDialog: { cwd: tab.cwd, tab } });
  },
  /** Change the settings of an open terminal, resuming its conversation when `claude` has to be started again. */
  updateClaude(key: number, options: ClaudeOptions) {
    const tab = state.tabs.find((other) => other.key === key);
    if (!tab?.claude) {
      this.closeClaudeDialog();
      return;
    }
    rememberProject(options.project);
    // A new key makes the panel start the terminal again
    const next = { ...tab, key: needsRestart(tab, options) ? nextKey++ : key, claude: { ...tab.claude, ...options } };
    set({
      ...state,
      tabs: state.tabs.map((other) => (other === tab ? next : other)),
      activeKey: state.activeKey === key ? next.key : state.activeKey,
      claudeDialog: null,
      folded: unfoldFor(next),
    });
  },
  closeClaudeDialog() {
    set({ ...state, claudeDialog: null });
  },
  /** Start Claude Code, in the saved conversation `sessionId` when one is given. */
  openClaude(cwd: string | undefined, options: ClaudeOptions, sessionId: string = crypto.randomUUID()) {
    rememberProject(options.project);
    const claude = { ...options, uid: crypto.randomUUID(), sessionId };
    add({ key: nextKey++, cwd, claude });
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
  setGroupBy(groupBy: TerminalGrouping) {
    localStorage.setItem(GROUP_KEY, groupBy);
    set({ ...state, groupBy });
  },
  toggleGroup(id: string) {
    const folded = state.folded.includes(id) ? state.folded.filter((other) => other !== id) : [...state.folded, id];
    set({ ...state, folded });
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
    set({ position: 'bottom', split: 1, visible: false, viewerHidden: false, tabs: [], activeKey: null, claudeDialog: null, groupBy: DEFAULT_GROUPING, folded: [] });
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
