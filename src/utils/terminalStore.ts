import { useSyncExternalStore } from 'react';
import { AGENT_KINDS, type AgentKind } from './agents';
import { GROUPINGS, groupId, minuteOf, type TerminalGrouping } from './terminalGroups';

/**
 * State of the terminal panel. A tiny store rather than props, because the
 * header button, the folder tree menu and the keyboard shortcut all drive it.
 */
export interface AgentOptions {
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

/** What it takes to bring the terminal of an agent back. */
export interface AgentSession extends AgentOptions {
  kind: AgentKind;
  uid: string;
  /** Empty until the agent tells it, for the ones that choose the id themselves. */
  sessionId: string;
  /** Said to it as long as the conversation is empty. */
  firstPrompt?: string;
  /** The bot whose conversation it is. What the bot is set to counts, not the options here. */
  bot?: string;
}

/** A conversation an agent saved earlier. */
export interface SavedSession {
  id: string;
  title: string;
  /** Milliseconds since 1970. */
  modified: number;
  /** What was said, when that is why it was found. */
  excerpt?: string | null;
}

export interface TerminalTab {
  key: number;
  cwd?: string;
  agent?: AgentSession;
  /** When something last happened in it, in milliseconds since 1970. */
  updated?: number;
}

const optionsKey = (kind: AgentKind) => `mdviewer.${kind}Options`;
const SESSIONS_KEY = 'mdviewer.claudeTerminals';
const PROJECTS_KEY = 'mdviewer.claudeProjects';
const NO_OPTIONS: AgentOptions = {
  name: '', project: '', model: '', effort: '', permissionMode: '', addDirs: '', addDirsMemory: false, systemPrompt: '', extraArgs: '', remoteControl: false,
};

const readJson = <T,>(key: string, fallback: T): T => {
  try {
    return JSON.parse(localStorage.getItem(key) ?? '') as T;
  } catch {
    return fallback;
  }
};

export const loadAgentOptions = (kind: AgentKind = 'claude'): AgentOptions => ({ ...NO_OPTIONS, ...readJson(optionsKey(kind), {}) });
export const hasAgentOptions = (kind: AgentKind) => localStorage.getItem(optionsKey(kind)) !== null;
export const saveAgentOptions = (kind: AgentKind, options: AgentOptions) => localStorage.setItem(optionsKey(kind), JSON.stringify(options));

/** The settings of an open terminal. Ones saved by an older version lack the newer settings. */
export const agentOptionsOf = (tab: TerminalTab): AgentOptions => ({ ...NO_OPTIONS, ...tab.agent });

/** The name and project only matter to this app; the rest is given to the agent when it starts. */
export const needsRestart = (tab: TerminalTab, options: AgentOptions) => {
  const current = agentOptionsOf(tab);
  return (Object.keys(NO_OPTIONS) as (keyof AgentOptions)[])
    .some((key) => key !== 'name' && key !== 'project' && current[key] !== options[key]);
};

/** Projects used so far, kept after their terminals are closed. */
export const loadProjects = () => readJson<string[]>(PROJECTS_KEY, []);
export const deleteProject = (name: string) =>
  localStorage.setItem(PROJECTS_KEY, JSON.stringify(loadProjects().filter((project) => project !== name)));
/** The project used last comes first, or last of all when it is only `known`. */
export const rememberProject = (name: string, known = false) => {
  const others = loadProjects().filter((project) => project !== name);
  if (name) localStorage.setItem(PROJECTS_KEY, JSON.stringify(known ? [...others, name] : [name, ...others]));
};

export type TerminalPosition = 'bottom' | 'right';

/** Number of terminals shown side by side. */
export const SPLITS = [1, 2, 4, 6, 8] as const;
export type TerminalSplit = (typeof SPLITS)[number];

export interface TerminalActivity {
  /** By which the app knows it while it runs. */
  id?: number;
  busy?: boolean;
  /** A phone has typed into it since the last key here. */
  phone?: boolean;
  /** Name of the conversation of an agent. */
  title?: string;
  /** It did not start, or ended with an error that is still shown. */
  failed?: boolean;
}

export interface TerminalState {
  split: TerminalSplit;
  position: TerminalPosition;
  visible: boolean;
  /** The file view is put away so the terminals get its space. */
  viewerHidden: boolean;
  /** The terminals are put away, and only their list is shown. */
  screenHidden: boolean;
  /** The list of the terminals is put away. */
  listHidden: boolean;
  /** Beside the files, the terminals are on the left. */
  swapped: boolean;
  tabs: TerminalTab[];
  activeKey: number | null;
  groupBy: TerminalGrouping;
  /** What the programs in the terminals are doing, by key. Not saved. */
  activity: Record<number, TerminalActivity>;
  /** Ids of the folded groups. */
  folded: string[];
  /** Open while the settings of a new agent terminal, or of the open one in `tab`, are being chosen. */
  agentDialog: { kind: AgentKind; cwd?: string; tab?: TerminalTab } | null;
  /** The content of a file with terminals to choose from, or why it could not be read or written. */
  transfer: { content?: string; error?: string } | null;
  /** The saved conversations are being looked through. */
  history: boolean;
}

const POSITION_KEY = 'mdviewer.terminalPosition';
const SWAPPED_KEY = 'mdviewer.terminalSwapped';
const VIEWER_KEY = 'mdviewer.viewerHidden';
const LIST_KEY = 'mdviewer.terminalListHidden';
const GROUP_KEY = 'mdviewer.terminalGroupBy';
/** Every terminal has a start folder, unlike a project. */
const DEFAULT_GROUPING: TerminalGrouping = 'cwd';
const FOLDED_KEY = 'mdviewer.terminalFoldedGroups';
/** The `uid` of the agent terminal shown last. Shells do not come back. */
const ACTIVE_KEY = 'mdviewer.activeTerminal';
const SPLIT_KEY = 'mdviewer.terminalSplit';
let nextKey = 1;

/** A terminal as saved. Before there were other agents, `claude` held what is now in `agent`. */
type SavedTab = { cwd?: string; updated?: number; agent?: AgentSession; claude?: Omit<AgentSession, 'kind'> };

const restore = ({ cwd, updated, agent, claude }: SavedTab): TerminalTab[] => {
  const found: AgentSession | undefined = agent ?? (claude && { ...claude, kind: 'claude' });
  return found && AGENT_KINDS.includes(found.kind) ? [{ key: nextKey++, cwd, updated, agent: found }] : [];
};

/** The state at startup: the agent terminals left open last time come back. */
export const initialState = (): TerminalState => {
  const tabs: TerminalTab[] = readJson<SavedTab[]>(SESSIONS_KEY, []).flatMap(restore);
  const uid = localStorage.getItem(ACTIVE_KEY);
  const active = tabs.find((tab) => tab.agent?.uid === uid) ?? tabs[0];
  const split = Number(localStorage.getItem(SPLIT_KEY));
  return {
    position: localStorage.getItem(POSITION_KEY) === 'right' ? 'right' : 'bottom',
    swapped: localStorage.getItem(SWAPPED_KEY) === 'true',
    split: SPLITS.find((count) => count === split) ?? 1,
    visible: tabs.length > 0,
    viewerHidden: tabs.length > 0 && localStorage.getItem(VIEWER_KEY) === 'true',
    // There is a terminal to begin with
    screenHidden: false,
    listHidden: localStorage.getItem(LIST_KEY) === 'true',
    tabs,
    activeKey: active?.key ?? null,
    groupBy: GROUPINGS.find((by) => by === localStorage.getItem(GROUP_KEY)) ?? DEFAULT_GROUPING,
    folded: readJson<string[]>(FOLDED_KEY, []),
    activity: {},
    agentDialog: null,
    transfer: null,
    history: false,
  };
};
let state: TerminalState = initialState();
let defaultCwd: string | undefined;
const listeners = new Set<() => void>();

const set = (next: TerminalState) => {
  if (next.tabs !== state.tabs) {
    const sessions = next.tabs.filter((tab) => tab.agent).map(({ cwd, updated, agent }) => ({ cwd, updated, agent }));
    localStorage.setItem(SESSIONS_KEY, JSON.stringify(sessions));
  }
  if (next.activeKey !== state.activeKey) {
    const uid = next.tabs.find((tab) => tab.key === next.activeKey)?.agent?.uid;
    if (uid) localStorage.setItem(ACTIVE_KEY, uid);
  }
  if (next.split !== state.split) localStorage.setItem(SPLIT_KEY, String(next.split));
  if (next.folded !== state.folded) localStorage.setItem(FOLDED_KEY, JSON.stringify(next.folded));
  // Without the terminal there would be nothing left to look at
  const visible = next.visible && !(next.screenHidden && next.listHidden);
  const viewerHidden = visible && !next.screenHidden && next.viewerHidden;
  if (viewerHidden !== state.viewerHidden) localStorage.setItem(VIEWER_KEY, String(viewerHidden));
  state = { ...next, visible, viewerHidden };
  listeners.forEach((listener) => listener());
};

/** The folded groups without the one of `tab`, so that it can be seen in the list. */
const unfoldFor = (tab: TerminalTab) => {
  const id = groupId(tab, state.groupBy);
  return state.folded.includes(id) ? state.folded.filter((other) => other !== id) : state.folded;
};

const add = (opened: TerminalTab) => {
  const tab = { ...opened, updated: Date.now() };
  set({ ...state, visible: true, screenHidden: false, tabs: [...state.tabs, tab], activeKey: tab.key, agentDialog: null, folded: unfoldFor(tab) });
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
    add({ key: nextKey++, cwd });
  },
  askAgent(kind: AgentKind, cwd: string | undefined = defaultCwd) {
    set({ ...state, agentDialog: { kind, cwd } });
  },
  editAgent(key: number) {
    const tab = state.tabs.find((other) => other.key === key);
    if (tab?.agent) set({ ...state, agentDialog: { kind: tab.agent.kind, cwd: tab.cwd, tab } });
  },
  /** Change the settings of an open terminal, resuming its conversation when the agent has to be started again. */
  updateAgent(key: number, options: AgentOptions) {
    const tab = state.tabs.find((other) => other.key === key);
    if (!tab?.agent) {
      this.closeAgentDialog();
      return;
    }
    rememberProject(options.project);
    // A new key makes the panel start the terminal again
    const next = { ...tab, key: needsRestart(tab, options) ? nextKey++ : key, agent: { ...tab.agent, ...options } };
    set({
      ...state,
      tabs: state.tabs.map((other) => (other === tab ? next : other)),
      activeKey: state.activeKey === key ? next.key : state.activeKey,
      agentDialog: null,
      folded: unfoldFor(next),
    });
  },
  setTransfer(transfer: TerminalState['transfer']) {
    set({ ...state, transfer });
  },
  closeAgentDialog() {
    set({ ...state, agentDialog: null });
  },
  /** Start an agent, in the saved conversation `sessionId` when one is given. Only Claude Code lets the app choose the id. */
  openAgent(kind: AgentKind, cwd: string | undefined, options: AgentOptions, sessionId: string = kind === 'claude' ? crypto.randomUUID() : '', firstPrompt?: string) {
    rememberProject(options.project);
    add({ key: nextKey++, cwd, agent: { ...options, kind, uid: crypto.randomUUID(), sessionId, ...(firstPrompt && { firstPrompt }) } });
  },
  /** Open the conversation of a bot, in place of the terminal `key` when one is given. */
  openBot({ id, name, agent: kind, dir, chatSessionId }: { id: string; name: string; agent: AgentKind; dir: string; chatSessionId: string }, key?: number) {
    const sessionId = chatSessionId || (kind === 'claude' ? crypto.randomUUID() : '');
    const tab: TerminalTab = { key: nextKey++, cwd: dir, updated: Date.now(), agent: { ...NO_OPTIONS, name, kind, uid: crypto.randomUUID(), sessionId, bot: id } };
    if (!state.tabs.some((other) => other.key === key)) {
      add(tab);
      return;
    }
    set({ ...state, tabs: state.tabs.map((other) => (other.key === key ? tab : other)), activeKey: state.activeKey === key ? tab.key : state.activeKey, folded: unfoldFor(tab) });
  },
  rename(key: number, name: string) {
    set({ ...state, tabs: state.tabs.map((tab) => (tab.key === key && tab.agent ? { ...tab, agent: { ...tab.agent, name } } : tab)) });
  },
  /** Bring an open terminal to the front. */
  show(key: number) {
    const tab = state.tabs.find((other) => other.key === key);
    if (tab) set({ ...state, visible: true, screenHidden: false, activeKey: key, folded: unfoldFor(tab) });
  },
  setHistory(history: boolean) {
    set({ ...state, history });
  },
  /** Go on with a saved conversation, in the terminal it is open in if there is one. */
  resume(kind: AgentKind, cwd: string, sessionId: string) {
    // Codex tells only the start of the id
    const isIt = ({ agent }: TerminalTab) => agent?.kind === kind && agent.sessionId !== '' && sessionId.startsWith(agent.sessionId);
    const open = state.tabs.find(isIt);
    if (open) this.show(open.key);
    else this.openAgent(kind, cwd, { ...loadAgentOptions(kind), name: '' }, sessionId);
    this.setHistory(false);
  },
  /** Remember the conversation an agent says it is in. */
  setSession(key: number, sessionId: string) {
    if (!state.tabs.some((tab) => tab.key === key && tab.agent && tab.agent.sessionId !== sessionId)) return;
    set({ ...state, tabs: state.tabs.map((tab) => (tab.key === key && tab.agent ? { ...tab, agent: { ...tab.agent, sessionId } } : tab)) });
  },
  /** In whole minutes, so that terminals that work at the same time do not keep changing places. */
  setUpdated(key: number, time: number) {
    const updated = Math.floor(time / 60_000) * 60_000;
    if (!updated || !state.tabs.some((tab) => tab.key === key && minuteOf(tab) !== updated)) return;
    set({ ...state, tabs: state.tabs.map((tab) => (tab.key === key ? { ...tab, updated } : tab)) });
  },
  setActivity(key: number, change: TerminalActivity) {
    const current = state.activity[key] ?? {};
    const same = (Object.keys(change) as (keyof TerminalActivity)[]).every((name) => current[name] === change[name]);
    if (same || !state.tabs.some((tab) => tab.key === key)) return;
    set({ ...state, activity: { ...state.activity, [key]: { ...current, ...change } } });
  },
  /** Show or hide the terminals, apart from their list; the first time also starts one. */
  toggle() {
    if (!state.visible && state.tabs.length === 0) this.open();
    else set({ ...state, visible: true, screenHidden: isScreenShown(state) });
  },
  setPosition(position: TerminalPosition) {
    localStorage.setItem(POSITION_KEY, position);
    set({ ...state, position });
  },
  swap() {
    localStorage.setItem(SWAPPED_KEY, String(!state.swapped));
    set({ ...state, swapped: !state.swapped });
  },
  toggleList() {
    const listHidden = state.visible && !state.listHidden;
    localStorage.setItem(LIST_KEY, String(listHidden));
    // Brought back alone when neither was shown
    set({ ...state, listHidden, ...(!state.visible && { visible: true, screenHidden: true }) });
  },
  setGroupBy(groupBy: TerminalGrouping) {
    localStorage.setItem(GROUP_KEY, groupBy);
    set({ ...state, groupBy });
  },
  toggleGroup(id: string) {
    const folded = state.folded.includes(id) ? state.folded.filter((other) => other !== id) : [...state.folded, id];
    set({ ...state, folded });
  },
  /** Folds or opens these groups. The ones of other groupings stay as they are. */
  foldGroups(ids: string[], fold: boolean) {
    const others = state.folded.filter((id) => !ids.includes(id));
    set({ ...state, folded: fold ? [...others, ...ids] : others });
  },
  setViewerHidden(viewerHidden: boolean) {
    if (viewerHidden !== state.viewerHidden) set({ ...state, viewerHidden });
  },
  /** Show `split` terminals at once, starting more shells if there are too few. */
  setSplit(split: TerminalSplit) {
    const added: TerminalTab[] = [];
    while (state.tabs.length + added.length < split) added.push({ key: nextKey++, cwd: defaultCwd, updated: Date.now() });
    const tabs = [...state.tabs, ...added];
    set({ ...state, split, visible: true, screenHidden: false, tabs, activeKey: state.activeKey ?? tabs[0].key });
  },
  select(key: number) {
    set({ ...state, screenHidden: false, activeKey: key });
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
    set({ position: 'bottom', split: 1, visible: false, viewerHidden: false, screenHidden: false, listHidden: false, swapped: false, tabs: [], activeKey: null, agentDialog: null, groupBy: DEFAULT_GROUPING, folded: [], activity: {}, transfer: null, history: false });
  },
};

export const useTerminalState = () => useSyncExternalStore(terminalStore.subscribe, terminalStore.get);

/** Whether the terminals themselves are shown, not only their list. */
export const isScreenShown = ({ visible, screenHidden }: TerminalState) => visible && !screenHidden;

/** Whether the terminal panel starts right below the header, which then holds its heading. */
export const reachesHeader = ({ visible, position, viewerHidden }: TerminalState) =>
  visible && (position === 'right' || viewerHidden);

/** Whether the terminal panel is on the left of the files and their folder. */
export const isOnLeft = ({ visible, position, swapped }: TerminalState) => visible && position === 'right' && swapped;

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
