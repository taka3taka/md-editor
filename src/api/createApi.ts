import { invoke } from '@tauri-apps/api/core';

/** Where things are made, and what the agent is told besides what to make. */
export interface CreateSettings {
  /** Gets a folder for everything that is made. */
  folder: string;
  /** One folder per line. */
  addDirs: string;
  rules: string;
}

/** Something an agent made. */
export interface Made {
  id: number;
  title: string;
  url: string;
  path: string;
  /** Seconds since 1970. */
  at: number;
  /** Where to work on it. Empty when it is not on this computer. */
  folder: string;
}

export const loadCreateSettings = () => invoke<CreateSettings>('create_settings');
/** Keeps the settings too. Tells where the new folder is. */
export const createFolder = (settings: CreateSettings, name: string) => invoke<string>('create_folder', { settings, name });
/** The newest first. */
export const listMade = () => invoke<Made[]>('made_list');
export const openMade = (id: number) => invoke<void>('made_open', { id });
