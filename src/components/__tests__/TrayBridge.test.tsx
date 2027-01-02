import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import TrayBridge from '../TrayBridge';
import type { TrayAction } from '../../api/trayApi';
import { loadAgentOptions, terminalStore } from '../../utils/terminalStore';

const tray = vi.hoisted(() => ({ choose: (_: unknown) => {}, make: (_: unknown) => {} }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve([])) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn((name: string, handler: (event: { payload: unknown }) => void) => { if (name === 'tray-action') tray.choose = (payload) => handler({ payload }); if (name === 'remote-make') tray.make = (payload) => handler({ payload }); return Promise.resolve(() => {}); }) }));
vi.mock('../../utils/platform', () => ({ getPlatform: () => 'mac' }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string, values?: { count?: number }) => (values?.count ? `${key} ${values.count}` : key), i18n: { language: 'en' } }) }));

const choose = (action: TrayAction) => act(() => tray.choose(action));
beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  vi.mocked(invoke).mockClear();
});

describe('TrayBridge', () => {
  it('tells what the agents do, and shows the one that is chosen', async () => {
    terminalStore.openAgent('claude', '/a', { ...loadAgentOptions('claude'), name: 'one' });
    terminalStore.openAgent('codex', '/b', loadAgentOptions('codex'));
    terminalStore.open('/c');
    const [one, two, shell] = terminalStore.get().tabs;
    render(<TrayBridge />);
    act(() => {
      terminalStore.setActivity(one.key, { id: 11 });
      terminalStore.setActivity(two.key, { id: 12, busy: true });
      terminalStore.setActivity(shell.key, { id: 13 });
    });
    await waitFor(() => expect(invoke).toHaveBeenLastCalledWith('tray_tell', { told: expect.objectContaining({ agents: [{ id: 11, name: 'one', busy: false }, { id: 12, name: 'Codex', busy: true }] }) }));
    choose({ type: 'terminal', id: 11 });
    expect(terminalStore.get().activeKey).toBe(one.key);
  });

  it('makes what a phone asks for', async () => {
    vi.mocked(invoke).mockImplementation(async (command) => (command === 'create_settings' ? { folder: '/works', addDirs: '', rules: 'r' } : command === 'create_folder' ? '/works/a' : []));
    render(<TrayBridge />);
    await act(async () => { tray.make(['site', 'a shop']); });
    await waitFor(() => expect(terminalStore.get().tabs).toHaveLength(1));
    expect(terminalStore.get().tabs[0]).toMatchObject({ cwd: '/works/a', agent: { kind: 'claude', name: 'a shop' } });
    expect(terminalStore.get().tabs[0].agent?.firstPrompt).toContain('種類: サイト');
  });

  it('ends what runs only after asking', async () => {
    terminalStore.open('/c');
    terminalStore.setActivity(terminalStore.get().tabs[0].key, { id: 1, busy: true });
    render(<TrayBridge />);
    choose({ type: 'ask', what: 'restart' });
    expect(screen.getByText('tray.askBusy 1')).toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith('tray_leave', expect.anything());
    fireEvent.click(screen.getByText('tray.restart'));
    expect(invoke).toHaveBeenCalledWith('tray_leave', { what: 'restart' });
  });
});
