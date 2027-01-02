import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string, values?: { name?: string }) => (values?.name ? `${key}:${values.name}` : key), i18n: { language: 'en' } }),
}));

const system = vi.hoisted(() => ({ changed: () => {} }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (_: string, handler: () => void) => { system.changed = handler; return Promise.resolve(() => {}); },
}));
const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import RemoteTab from '../settings/RemoteTab';

const phone = { name: 'Phone', key: 'k1', added: 0, online: false, mayType: false, unsaved: false };
const online = { connection: 'online', number: 'n1', devices: [phone], pairing: false, asking: null as { name: string; number: string } | null };
let status: unknown;
const change = (next: unknown) => act(async () => { status = next; system.changed(); });

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation((command: string) => {
    if (command === 'remote_status') return Promise.resolve(status);
    if (command === 'remote_pair') {
      status = { enabled: true, relay: 'a.b', host: { ...online, pairing: true } };
      return Promise.resolve({ rows: ['101', '010', '101'], text: 'the code' });
    }
    return Promise.resolve();
  });
});

describe('RemoteTab', () => {
  it('is off until a relay is given and it is turned on', async () => {
    status = { enabled: false, relay: '', host: null };
    render(<RemoteTab />);
    const toggle = await screen.findByRole('switch');
    expect(toggle).not.toBeChecked();
    expect(toggle).toBeDisabled();
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'relay.example.com' } });
    fireEvent.click(toggle);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('remote_configure', { enabled: true, relay: 'relay.example.com' }));
  });

  it('shows the code, asks before a phone gets in, and closes when it is done', async () => {
    status = { enabled: true, relay: 'a.b', host: online };
    render(<RemoteTab />);
    fireEvent.click(await screen.findByRole('button', { name: 'settings.remote.add' }));
    expect(await screen.findByRole('img')).toBeInTheDocument();
    await change({ enabled: true, relay: 'a.b', host: { ...online, pairing: true, asking: { name: 'New', number: '0427' } } });
    expect(await screen.findByText('settings.remote.askTitle:New')).toBeInTheDocument();
    expect(screen.getByText('0427')).toBeInTheDocument();
    expect(screen.queryByRole('img')).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith('remote_answer', expect.anything());
    fireEvent.click(screen.getByRole('button', { name: 'settings.remote.allow' }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('remote_answer', { number: '0427', allow: true }));
    await change({ enabled: true, relay: 'a.b', host: online });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('removes a phone only after asking', async () => {
    status = { enabled: true, relay: 'a.b', host: online };
    render(<RemoteTab />);
    fireEvent.click(await screen.findByRole('button', { name: 'settings.remote.remove' }));
    expect(invoke).not.toHaveBeenCalledWith('remote_revoke', expect.anything());
    const buttons = await screen.findAllByRole('button', { name: 'settings.remote.remove' });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('remote_revoke', { key: 'k1' }));
  });

  it('lets a phone type only after asking, and takes it back at once', async () => {
    status = { enabled: true, relay: 'a.b', host: online };
    render(<RemoteTab />);
    fireEvent.click(await screen.findByRole('switch', { name: 'settings.remote.mayType' }));
    expect(await screen.findByText('settings.remote.mayTypeDescription')).toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith('remote_allow_typing', expect.anything());
    fireEvent.click(screen.getByRole('button', { name: 'settings.remote.allow' }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('remote_allow_typing', { key: 'k1', allow: true }));
    await change({ enabled: true, relay: 'a.b', host: { ...online, devices: [{ ...phone, mayType: true }] } });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    fireEvent.click(screen.getByRole('switch', { name: 'settings.remote.mayType' }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('remote_allow_typing', { key: 'k1', allow: false }));
  });

  it('says so when a removal was not saved', async () => {
    status = { enabled: true, relay: 'a.b', host: { ...online, devices: [{ ...phone, unsaved: true }] } };
    render(<RemoteTab />);
    expect(await screen.findByText('settings.remote.unsaved')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'settings.remote.remove' })).toBeEnabled();
  });

  it('tells the number when the relay does not know this computer', async () => {
    status = { enabled: true, relay: 'a.b', host: { ...online, connection: 'denied', devices: [] } };
    render(<RemoteTab />);
    expect(await screen.findByText('n1')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'settings.remote.add' })).toBeDisabled();
  });

  it('makes the code useless when the settings are closed', async () => {
    status = { enabled: true, relay: 'a.b', host: online };
    render(<RemoteTab />).unmount();
    expect(invoke).toHaveBeenCalledWith('remote_cancel_pairing');
  });
});
