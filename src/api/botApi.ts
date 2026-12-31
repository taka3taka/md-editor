import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { AgentKind } from '../utils/agents';

export const BOT_PERMISSIONS = ['ask', 'edit', 'auto'] as const;
export type BotPermission = (typeof BOT_PERMISSIONS)[number];

/** What the user chooses for a bot. */
export interface BotSettings {
  name: string;
  agent: AgentKind;
  model: string;
  effort: string;
  permission: BotPermission;
  /** One folder per line. */
  workDirs: string;
}

export interface Bot extends BotSettings {
  id: string;
  /** Its folder. */
  dir: string;
  memoryLines: number;
  chatSessionId: string;
  /** `silent` while the agent did not answer to this app, as it may wait to be trusted. */
  chat: 'closed' | 'open' | 'silent';
  /** Questions that wait for the user. */
  attention: number;
  /** A schedule is being run. */
  running: boolean;
}

export type ItemStatus = 'planned' | 'working' | 'waiting' | 'needs-you' | 'done' | 'canceled';

/** All times are seconds since 1970. */
export interface BotItem {
  number: number;
  title: string;
  description: string;
  status: ItemStatus;
  /** What it waits for. */
  note: string;
  updatedAt: number;
  question: { id: number; text: string; options: string[]; recommended: number | null } | null;
  /** The bot did not hear yet what the user said. */
  untold: boolean;
  /** The newest first. */
  events: { actor: 'owner' | 'bot'; body: string; at: number }[];
}

export interface BotSchedule {
  id: number;
  title: string;
  prompt: string;
  cron: string;
  enabled: boolean;
  /** Proposed by the bot. */
  byBot: boolean;
  nextAt: number | null;
  failures: number;
}

export interface BotRun {
  id: number;
  scheduleId: number | null;
  title: string;
  dueAt: number;
  status: 'waiting' | 'running' | 'done' | 'quiet' | 'failed' | 'missed' | 'stopped' | 'interrupted';
  result: string;
  startedAt: number | null;
  endedAt: number | null;
  /** What it was not allowed to use: the tool, with what, and whether that could be allowed. */
  denied: [tool: string, detail: string, canAllow: boolean][];
}

export interface MemoryChange {
  id: number;
  cause: 'bot' | 'run' | 'owner' | 'forget' | 'undo';
  added: string[];
  removed: string[];
  /** Had vanished, and was brought back. */
  restored: string[];
  /** Something in it looks like a password. */
  secret: boolean;
  at: number;
}

/** What an agent outside of the app would like to have. Nothing happens before the user allows it. */
export interface BotProposal {
  id: number;
  plan: Omit<BotSettings, 'permission'> & {
    /** The bot it is for, or empty for a new one. */
    bot: string;
    role: string;
    reason: string;
    commands: string[];
    schedules: { id: number | null; title: string; prompt: string; cron: string }[];
  };
  botName: string | null;
  /** For each schedule, the one it takes the place of. */
  before: (BotSchedule | null)[];
  /** For each command, whether it is allowed already, and whether its scripts are the same as then. */
  known: (boolean | null)[];
  at: number;
}

export interface BotCommand {
  id: number;
  command: string;
  changed: boolean;
}

export interface BotPage {
  items: BotItem[];
  schedules: BotSchedule[];
  runs: BotRun[];
  history: MemoryChange[];
  /** Tools the user allowed for runs. */
  allowed: string[];
  /** Commands that runs may start, word for word. `changed` when their scripts are not the same any more. */
  commands: BotCommand[];
}

export const listBots = () => invoke<Bot[]>('bots_list');
export const createBot = (id: string, bot: BotSettings, role: string) => invoke<void>('bot_create', { id, bot, role });
export const updateBot = (id: string, bot: BotSettings) => invoke<void>('bot_update', { bot: { ...bot, id } });
export const deleteBot = (id: string) => invoke<void>('bot_delete', { id });
export const readBotPage = (id: string) => invoke<BotPage>('bot_page', { id });
/** Tells whether the conversation has to be opened for the bot to hear it. */
export const answerBot = (id: string, question: number, text: string) => invoke<boolean>('bot_answer', { id, question, text });
export const setBotItem = (id: string, number: number, status: ItemStatus) => invoke<void>('bot_set_item', { id, number, status });
export const undoMemory = (id: string, change: number) => invoke<void>('bot_undo_memory', { id, change });
export const saveSchedule = (id: string, schedule: number | null, values: Pick<BotSchedule, 'title' | 'prompt' | 'cron' | 'enabled'>) =>
  invoke<void>('bot_save_schedule', { id, schedule, ...values });
export const enableSchedule = (id: string, schedule: number, enabled: boolean) => invoke<void>('bot_enable_schedule', { id, schedule, enabled });
export const removeSchedule = (id: string, schedule: number) => invoke<void>('bot_remove_schedule', { id, schedule });
export const runNow = (id: string, schedule: number) => invoke<void>('bot_run_now', { id, schedule });
export const stopRun = (id: string, run: number) => invoke<void>('bot_stop_run', { id, run });
export const allowTool = (id: string, tool: string, allow: boolean) => invoke<void>('bot_allow_tool', { id, tool, allow });
export const listProposals = () => invoke<BotProposal[]>('bot_proposals');
/** Tells which bot it is for; `id` is for a new one. */
export const allowProposal = (proposal: number, id: string) => invoke<string>('bot_allow_proposal', { proposal, id });
export const declineProposal = (proposal: number) => invoke<void>('bot_decline_proposal', { proposal });
export const addCommand = (id: string, command: string) => invoke<void>('bot_add_command', { id, command });
export const removeCommand = (id: string, command: number) => invoke<void>('bot_remove_command', { id, command });
export const onBotsChanged = (handler: () => void) => listen('bots-changed', handler);
