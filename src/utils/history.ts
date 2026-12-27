import { invoke } from '@tauri-apps/api/core';
import type { AgentKind } from './agents';

/** A folder in which conversations were held. */
export interface HistoryProject {
  cwd: string;
  /** Conversations a person held, and runs a program started. */
  held: number;
  automatic: number;
  /** Milliseconds since 1970. */
  modified: number;
}

export interface HistorySession {
  kind: AgentKind;
  id: string;
  title: string;
  cwd: string;
  modified: number;
  automatic: boolean;
  /** What was said and where in the conversation, when that is why it was found. */
  excerpt: string | null;
  at: number | null;
}

export type EntryKind = 'user' | 'assistant' | 'thinking' | 'tool' | 'result' | 'note';

export interface HistoryEntry {
  /** The place in the conversation. Several entries can share it. */
  at: number;
  kind: EntryKind;
  name: string | null;
  text: string;
  /** The text was longer. */
  cut: boolean;
  time: string | null;
}

export interface HistoryPage {
  entries: HistoryEntry[];
  start: number;
  end: number;
  /** There is more before `start`, or after `end`. */
  before: boolean;
  after: boolean;
}

export interface HistoryPlace {
  at: number;
  excerpt: string;
}

export const historyApi = {
  projects: (kind: AgentKind) => invoke<HistoryProject[]>('history_projects', { kind }),
  sessions: (kind: AgentKind, cwd: string) => invoke<{ sessions: HistorySession[]; exists: boolean }>('history_sessions', { kind, cwd }),
  search: (kinds: AgentKind[], cwd: string | null, search: string, automatic: boolean) =>
    invoke<HistorySession[]>('history_search', { kinds, cwd, search, automatic }),
  /** The part that ends before a place or begins at one, or the last part. */
  page: (kind: AgentKind, id: string, { before = null, after = null }: { before?: number | null; after?: number | null } = {}) =>
    invoke<HistoryPage>('history_page', { kind, id, before, after }),
  find: (kind: AgentKind, id: string, search: string) => invoke<HistoryPlace[]>('history_find', { kind, id, search }),
};

const isSaid = (entry: HistoryEntry) => entry.kind === 'user' || entry.kind === 'assistant';

/** A message by itself, or everything done until the next one. */
export type HistoryBlock = { said: HistoryEntry } | { done: HistoryEntry[] };

export const toBlocks = (entries: HistoryEntry[]): HistoryBlock[] => {
  const blocks: HistoryBlock[] = [];
  for (const entry of entries) {
    const last = blocks[blocks.length - 1];
    if (isSaid(entry)) blocks.push({ said: entry });
    else if (last && 'done' in last) last.done.push(entry);
    else blocks.push({ done: [entry] });
  }
  return blocks;
};

/** The last part of a path, which is what a folder is known by. */
export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
