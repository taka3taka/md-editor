import { AGENTS, AGENT_KINDS, type AgentKind } from './agents';
import {
  agentOptionsOf, hasAgentOptions, loadAgentOptions, loadProjects, rememberProject, saveAgentOptions, terminalStore,
  type AgentOptions, type TerminalTab,
} from './terminalStore';

/** The agent terminals in a file, to take them to another Mac or bring them back. The conversations themselves stay with the agents. */
const TYPE = 'md-editor-terminals';
const VERSION = 1;

export interface FileTerminal {
  kind: AgentKind;
  cwd: string;
  sessionId: string;
  options: AgentOptions;
}

export interface TerminalFile {
  terminals: FileTerminal[];
  projects: string[];
  /** The settings a new terminal starts with. */
  defaults: Partial<Record<AgentKind, AgentOptions>>;
}

export const exportTerminals = (tabs: TerminalTab[]): string => {
  const file: TerminalFile = {
    terminals: tabs.flatMap((tab) => {
      // A bot is only on this computer
      if (!tab.agent || tab.agent.bot) return [];
      const { kind, sessionId, uid: _uid, firstPrompt: _firstPrompt, ...options } = agentOptionsOf(tab) as AgentOptions & NonNullable<TerminalTab['agent']>;
      return [{ kind, cwd: tab.cwd ?? '', sessionId, options }];
    }),
    projects: loadProjects(),
    defaults: Object.fromEntries(AGENT_KINDS.filter(hasAgentOptions).map((kind) => [kind, readDefaults(kind, loadAgentOptions(kind))])),
  };
  return JSON.stringify({ type: TYPE, version: VERSION, ...file }, null, 2);
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);
const text = (value: unknown) => (typeof value === 'string' ? value : '');
const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
const isKind = (value: unknown): value is AgentKind => AGENT_KINDS.includes(value as AgentKind);

/** Only what the app knows, in the type it expects. */
const readOptions = (kind: AgentKind, value: unknown): AgentOptions => {
  const given = isRecord(value) ? value : {};
  const empty = agentOptionsOf({ key: 0 });
  const options = Object.fromEntries(
    Object.entries(empty).map(([key, fallback]) => [key, typeof given[key] === typeof fallback ? given[key] : fallback]),
  ) as unknown as AgentOptions;
  // The agent would take a value that starts with a dash for one more argument, which would not show as such
  for (const key of ['name', 'model', 'effort'] as const) if (options[key].trim().startsWith('-')) options[key] = '';
  options.addDirs = options.addDirs.split('\n').filter((dir) => !dir.trim().startsWith('-')).join('\n');
  // A mode the app does not offer, such as skipping every check, does not get in through a file either
  return { ...options, permissionMode: AGENTS[kind].permissionModes.includes(options.permissionMode) ? options.permissionMode : '' };
};

/**
 * Defaults are saved without being shown, and used for every later terminal. So
 * only what cannot change what an agent may do, or is told, is taken from a file.
 */
const readDefaults = (kind: AgentKind, value: unknown): AgentOptions => {
  const { project, model, effort } = readOptions(kind, value);
  return { ...agentOptionsOf({ key: 0 }), project, model, effort };
};

/** Throws when it is not a file written by `exportTerminals`. */
export const parseTerminals = (content: string): TerminalFile => {
  const file: unknown = JSON.parse(content);
  if (!isRecord(file) || file.type !== TYPE || file.version !== VERSION) throw new Error('Not a terminal file');
  const defaults = isRecord(file.defaults) ? file.defaults : {};
  return {
    terminals: list(file.terminals).filter(isRecord).flatMap(({ kind, cwd, sessionId, options }) => (isKind(kind) ? [{
      kind,
      cwd: text(cwd),
      sessionId: /^[0-9a-f-]{8,36}$/i.test(text(sessionId)) ? text(sessionId) : '',
      options: readOptions(kind, options),
    }] : [])),
    projects: list(file.projects).map((name) => text(name).trim()).filter(Boolean),
    defaults: Object.fromEntries(AGENT_KINDS.filter((kind) => isRecord(defaults[kind])).map((kind) => [kind, readDefaults(kind, defaults[kind])])),
  };
};

/** Whether its conversation is in one of the terminals already. Codex may have told only the start of the id. */
export const isOpen = ({ kind, sessionId }: FileTerminal, tabs: TerminalTab[]) =>
  Boolean(sessionId) && tabs.some(({ agent }) =>
    agent?.kind === kind && Boolean(agent.sessionId) && (agent.sessionId.startsWith(sessionId) || sessionId.startsWith(agent.sessionId)));

/** Start the chosen terminals next to the open ones. What this Mac already has is kept. */
export const importTerminals = (file: TerminalFile, chosen: FileTerminal[]) => {
  file.projects.filter((name) => !loadProjects().includes(name)).forEach((name) => rememberProject(name, true));
  AGENT_KINDS.forEach((kind) => {
    const defaults = file.defaults[kind];
    if (defaults && !hasAgentOptions(kind)) saveAgentOptions(kind, defaults);
  });
  chosen
    .filter((terminal) => !isOpen(terminal, terminalStore.get().tabs))
    .forEach(({ kind, cwd, options, sessionId }) => terminalStore.openAgent(kind, cwd || undefined, options, sessionId || undefined));
};
