import { useSyncExternalStore } from 'react';
import { createBot, deleteBot, listBots, updateBot, type Bot, type BotSettings } from '../api/botApi';
import type { AgentKind } from './agents';
import { getPlatform } from './platform';
import { terminalStore } from './terminalStore';

/** State of the bots, for the button in the header, the list, and the page of a bot. */
export interface BotState {
  /** The list is shown. */
  visible: boolean;
  /** Missing until they were read. */
  bots?: Bot[];
  error?: string;
  /** The bot whose page is shown. */
  selected: string | null;
  /** The settings of a new bot, or of the one with this id, are being chosen. */
  dialog: { id?: string } | null;
}

const STARTS_WITH = ['agent', 'model', 'effort', 'permission', 'workDirs'] as const;
const VISIBLE_KEY = 'mdviewer.botsVisible';

/** So far only tried on the Mac. */
export const hasBots = () => getPlatform() === 'mac';

const initial = (): BotState => ({ visible: hasBots() && localStorage.getItem(VISIBLE_KEY) === 'true', selected: null, dialog: null });
let state = initial();
const listeners = new Set<() => void>();

const set = (change: Partial<BotState>) => {
  state = { ...state, ...change };
  listeners.forEach((listener) => listener());
};

const tabOf = (id: string) => terminalStore.get().tabs.find((tab) => tab.agent?.bot === id);

export const botStore = {
  get: () => state,
  subscribe(listener: () => void) {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  },
  async load() {
    try {
      const bots = await listBots();
      set({ bots, error: undefined, selected: bots.some(({ id }) => id === state.selected) ? state.selected : null });
      // The terminal of a bot that was deleted could only fail, at every start
      for (const { key, agent } of terminalStore.get().tabs) if (agent?.bot && !bots.some(({ id }) => id === agent.bot)) terminalStore.close(key);
    } catch (error) {
      set({ error: String(error) });
    }
  },
  toggle() {
    localStorage.setItem(VISIBLE_KEY, String(!state.visible));
    set({ visible: !state.visible, selected: state.visible ? null : state.selected });
  },
  /** Show the page of a bot, or with `null` the files again. */
  select(selected: string | null) {
    if (selected) terminalStore.setViewerHidden(false);
    if (selected !== state.selected) set({ selected });
  },
  ask(id?: string) {
    set({ dialog: { id } });
  },
  closeDialog() {
    set({ dialog: null });
  },
  /** Open the conversation of a bot, or go to it. */
  openChat(bot: Bot) {
    const open = tabOf(bot.id);
    if (open && !terminalStore.get().activity[open.key]?.failed) terminalStore.show(open.key);
    else terminalStore.openBot(bot, open?.key);
  },
  /** Go on with a saved conversation. The one of a bot needs the bot, and must not run twice. */
  async resume(kind: AgentKind, cwd: string, sessionId: string) {
    const bots = hasBots() ? await listBots().catch(() => []) : [];
    const bot = bots.find((other) => other.dir === cwd && other.agent === kind && other.chatSessionId === sessionId);
    if (!bot) {
      terminalStore.resume(kind, cwd, sessionId);
      return;
    }
    this.openChat(bot);
    terminalStore.setHistory(false);
  },
  async create(settings: BotSettings, role: string) {
    const id = crypto.randomUUID();
    await createBot(id, settings, role);
    await this.load();
    this.closeDialog();
    this.select(id);
    const bot = state.bots?.find((other) => other.id === id);
    if (bot) this.openChat(bot);
  },
  async update(id: string, settings: BotSettings) {
    const before = state.bots?.find((other) => other.id === id);
    await updateBot(id, settings);
    await this.load();
    this.closeDialog();
    const bot = state.bots?.find((other) => other.id === id);
    const open = tabOf(id);
    if (!bot || !open) return;
    // The others only apply when the agent starts
    if (before && STARTS_WITH.every((key) => before[key] === bot[key])) terminalStore.rename(open.key, bot.name);
    else terminalStore.openBot(bot, open.key);
  },
  async remove(id: string) {
    await deleteBot(id);
    this.closeDialog();
    await this.load();
  },
  reset() {
    state = initial();
    set({});
  },
};

export const useBotState = () => useSyncExternalStore(botStore.subscribe, botStore.get);
