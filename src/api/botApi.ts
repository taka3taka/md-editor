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
}

export const listBots = () => invoke<Bot[]>('bots_list');
export const createBot = (id: string, bot: BotSettings, role: string) => invoke<void>('bot_create', { id, bot, role });
export const updateBot = (id: string, bot: BotSettings) => invoke<void>('bot_update', { bot: { ...bot, id } });
export const deleteBot = (id: string) => invoke<void>('bot_delete', { id });
export const onBotsChanged = (handler: () => void) => listen('bots-changed', handler);
