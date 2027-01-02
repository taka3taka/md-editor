import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { MakeKind } from '../utils/createRequest';

/** Showing the terminals on a phone. The Rust side does all of it. */
export interface RemoteDevice {
  name: string;
  key: string;
  /** Milliseconds since 1970. */
  added: number;
  online: boolean;
  /** Whether it may type, and not only look. */
  mayType: boolean;
  /** Removed, but it would be back after a restart. */
  unsaved: boolean;
}

export interface RemoteStatus {
  enabled: boolean;
  /** Name of the relay server, without `https://`. */
  relay: string;
  /** Missing while it is off, or could not be started. */
  host: {
    connection: 'off' | 'connecting' | 'online' | 'denied' | 'failed';
    /** What the relay has to be told so that it lets this computer in. */
    number: string;
    devices: RemoteDevice[];
    /** A QR code is valid. */
    pairing: boolean;
    /** The phone that waits for an answer. It shows the same number. */
    asking: { name: string; number: string } | null;
  } | null;
}

/** `null` where this is not supported. */
export const getRemoteStatus = () => invoke<RemoteStatus | null>('remote_status');
export const configureRemote = (enabled: boolean, relay: string) => invoke<void>('remote_configure', { enabled, relay });
/** `rows` are those of a QR code, `1` for dark, and `text` is what it says. */
export interface PairingCode { rows: string[]; text: string }
/** An earlier code stops working. */
export const startRemotePairing = () => invoke<PairingCode>('remote_pair');
export const cancelRemotePairing = () => invoke<void>('remote_cancel_pairing');
export const answerRemotePhone = (number: string, allow: boolean) => invoke<void>('remote_answer', { number, allow });
export const revokeRemotePhone = (key: string) => invoke<void>('remote_revoke', { key });
export const allowRemoteTyping = (key: string, allow: boolean) => invoke<void>('remote_allow_typing', { key, allow });
/** Whose devices they are, when the relay has accounts. */
export interface RemoteAccount {
  origin: string;
  /** Of this Mac. */
  key: string;
  /** Missing before the login, and after this Mac was stopped. */
  me: { name: string; devices: { key: string; kind: 'mde' | 'mdr'; name: string; added: number; seen: number | null }[] } | null;
}
export const getRemoteAccount = () => invoke<RemoteAccount | null>('remote_account');
/** Opens the browser, which shows the same code. */
export const loginRemote = () => invoke<string>('remote_login');
export const logoutRemote = () => invoke<void>('remote_logout');
export const onRemoteChanged = (handler: () => void) => listen('remote-changed', handler);
/** Tells the id of a terminal that a phone has typed into. */
export const onRemoteTyped = (handler: (id: number) => void) => listen<number>('remote-typed', ({ payload }) => handler(payload));
/** Tells what a phone wants to have made. */
export const onRemoteMake = (handler: (kind: MakeKind, request: string) => void) =>
  listen<[MakeKind, string]>('remote-make', ({ payload }) => handler(...payload));
/** Tells that a phone gave a terminal its size, or left. */
export const onRemoteFit = (handler: (id: number, size: [cols: number, rows: number] | null) => void) =>
  listen<[number, [number, number] | null]>('remote-fit', ({ payload }) => handler(...payload));
/** Gives the terminal its own size again. */
export const unfitRemote = (id: number) => invoke<void>('remote_unfit', { id });
