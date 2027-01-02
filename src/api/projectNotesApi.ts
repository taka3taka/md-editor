import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { emit, listen } from '@tauri-apps/api/event';
import type { TerminalTab } from '../utils/terminalStore';

export interface NotesFolder {
  folder: string;
  /** The repositories with a note. */
  repos: string[];
}

export const getNotesFolder = () => invoke<NotesFolder>('notes_folder');
export const setNotesFolder = (folder: string) => invoke<void>('set_notes_folder', { folder });
/** In the preview, as when a script asks for it. */
export const openProjectNote = (path: string) => emit('open-file', { file_path: path, show: true });

/** What an agent was given besides says more about the project than where it was started. */
const foldersOf = (tab: TerminalTab) => [...(tab.agent?.addDirs.split('\n') ?? []), tab.cwd ?? ''].map((dir) => dir.trim()).filter(Boolean);

/** Where the notes of the projects are that the terminals work on, by key. */
export const useProjectNotes = (tabs: TerminalTab[]): Record<number, string> => {
  const [notes, setNotes] = useState<Record<number, string>>({});
  const asked = JSON.stringify(tabs.map((tab) => [tab.key, foldersOf(tab)]));

  useEffect(() => {
    const terminals = JSON.parse(asked) as [number, string[]][];
    let over = false;
    const look = () => void invoke<(string | null)[]>('project_notes', { terminals: terminals.map(([, dirs]) => dirs) })
      .then((found) => {
        if (over || !Array.isArray(found)) return;
        setNotes(Object.fromEntries(terminals.flatMap(([key], index) => (found[index] ? [[key, found[index]]] : []))));
      })
      .catch(() => {});
    look();
    // Notes are written in other apps
    window.addEventListener('focus', look);
    const unlisten = listen('project-notes-changed', look).catch(() => () => {});
    return () => {
      over = true;
      window.removeEventListener('focus', look);
      void unlisten.then((stop) => stop?.());
    };
  }, [asked]);

  return notes;
};
