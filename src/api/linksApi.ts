import { useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getPlatform } from '../utils/platform';

/** Other services of the user that the app can be linked to. */
export const LINK_KINDS = ['sites', 'files', 'notes'] as const;
export type LinkKind = (typeof LINK_KINDS)[number];

export interface Link {
  kind: LinkKind;
  /** Where the service answers. */
  base: string;
  /** Who allowed it. Empty when it is not linked. */
  user: string;
}

export type LinkStatus = 'pending' | 'denied' | 'expired' | 'ok';
/** What fails without a link fails with this. */
export const NOT_LINKED = 'notLinked';
/** Links are made only where the keychain is. */
export const hasLinks = () => getPlatform() === 'mac';

/** Opens the browser. Tells the code to compare. */
export const startLink = (kind: LinkKind, base: string) => invoke<string>('link_start', { kind, base });
export const pollLink = (kind: LinkKind) => invoke<LinkStatus>('link_poll', { kind });
/** `false` when the service could not be told. */
export const removeLink = (kind: LinkKind) => invoke<boolean>('link_remove', { kind });

const CHECK_MS = 60 * 60_000;
let links: Link[] | null = null;
let checked = 0;
const listeners = new Set<() => void>();
const load = async () => {
  const found = await invoke<Link[]>('links').catch(() => null);
  if (!Array.isArray(found)) return;
  links = found;
  listeners.forEach((tell) => tell());
};
export const reloadLinks = load;
/** A link can be ended in the browser too. */
const check = () => {
  if (Date.now() - checked < CHECK_MS) return;
  checked = Date.now();
  void invoke('links_check').catch(() => {});
};
let stop: (() => void) | undefined;
const subscribe = (tell: () => void) => {
  listeners.add(tell);
  if (listeners.size === 1 && hasLinks()) {
    const heard = listen('links-changed', () => void load()).catch(() => () => {});
    window.addEventListener('focus', check);
    stop = () => { window.removeEventListener('focus', check); void heard.then((end) => end?.()); };
    void load().then(check);
  }
  return () => {
    listeners.delete(tell);
    if (listeners.size === 0) { stop?.(); stop = undefined; links = null; }
  };
};

/** `null` until they are known. */
export const useLinks = () => useSyncExternalStore(subscribe, () => links);
export const isLinked = (all: Link[] | null, kind: LinkKind) => !hasLinks() || Boolean(all?.find((link) => link.kind === kind)?.user);
export const useLinked = (kind: LinkKind) => isLinked(useLinks(), kind);
