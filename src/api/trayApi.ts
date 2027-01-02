import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** What the menu of the icon in the menu bar shows besides what the app knows by itself. */
export interface TrayContent {
  agents: { id: number; name: string; busy: boolean }[];
  /** What bots wait for. */
  attention: number;
  words: Record<string, string>;
}

export type Leaving = 'restart' | 'quit';
/** What was chosen there that is up to the window. */
export type TrayAction = { type: 'terminal'; id: number } | { type: 'create' } | { type: 'ask'; what: Leaving };

export const tellTray = (told: TrayContent) => invoke<void>('tray_tell', { told });
export const leaveApp = (what: Leaving) => invoke<void>('tray_leave', { what });
export const onTrayAction = (handler: (action: TrayAction) => void) => listen<TrayAction>('tray-action', ({ payload }) => handler(payload));
