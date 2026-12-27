import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { invoke } from '@tauri-apps/api/core';
import type { Bot } from '../../../api/botApi';
import { botStore } from '../../../utils/botStore';
import { exportTerminals } from '../../../utils/terminalFile';
import { terminalStore } from '../../../utils/terminalStore';
import BotDialog from '../BotDialog';
import BotHome from '../BotHome';
import BotPanel, { useBots } from '../BotPanel';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('../../../utils/platform', () => ({ getPlatform: () => 'mac' }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

const mina: Bot = {
  id: 'mina', name: 'ミナ', agent: 'claude', model: '', effort: '', permission: 'ask', workDirs: '', dir: '/home/bots/mina', memoryLines: 2, chatSessionId: 'session', chat: 'closed',
};
let bots: Bot[];
let refuse: string | undefined;
const calls = (command: string) => vi.mocked(invoke).mock.calls.filter(([name]) => name === command).map(([, args]) => args);

const Screen = ({ onOpenFile = () => {} }: { onOpenFile?: (path: string) => void }) => {
  useBots();
  return <><BotPanel /><BotHome onOpenFile={onOpenFile} /><BotDialog /></>;
};
const open = async (onOpenFile?: (path: string) => void) => {
  render(<Screen onOpenFile={onOpenFile} />);
  await act(async () => { botStore.toggle(); });
};

beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  botStore.reset();
  bots = [mina];
  refuse = undefined;
  vi.mocked(invoke).mockReset().mockImplementation(async (command, args) => {
    if (refuse && command !== 'bots_list') throw refuse;
    const { id, bot } = (args ?? {}) as { id: string; bot: Bot };
    if (command === 'bots_list') return bots;
    if (command === 'bot_create') bots = [...bots, { ...mina, ...bot, id, chatSessionId: '' }];
    if (command === 'bot_update') bots = bots.map((other) => (other.id === bot.id ? { ...other, ...bot } : other));
    if (command === 'bot_delete') bots = bots.filter((other) => other.id !== id);
    return undefined;
  });
});

describe('bots', () => {
  it('opens one conversation for each bot', async () => {
    await open();
    await userEvent.click(await screen.findByText('ミナ'));
    await userEvent.click(screen.getByText('bots.openChat'));
    const [tab] = terminalStore.get().tabs;
    expect(tab).toMatchObject({ cwd: '/home/bots/mina', agent: { bot: 'mina', kind: 'claude', sessionId: 'session', name: 'ミナ' } });
    terminalStore.open('/other');
    await userEvent.click(screen.getByText('bots.openChat'));
    expect(terminalStore.get().tabs).toHaveLength(2);
    expect(terminalStore.get().activeKey).toBe(tab.key);
  });

  it('makes a bot from its name alone and starts to talk', async () => {
    await open();
    await userEvent.click(screen.getByLabelText('bots.new'));
    await userEvent.type(screen.getByLabelText(/bots\.name/), 'Release Notes');
    await userEvent.click(screen.getByText('bots.create'));
    await waitFor(() => expect(botStore.get().dialog).toBeNull());
    const [{ id, bot, role }] = calls('bot_create') as { id: string; bot: Bot; role: string }[];
    expect(bot).toMatchObject({ name: 'Release Notes', agent: 'claude', permission: 'ask' });
    expect(role).toBe('');
    expect(botStore.get().selected).toBe(id);
    expect(terminalStore.get().tabs[0].agent?.bot).toBe(id);
  });

  it('says what is wrong and keeps what was typed', async () => {
    await open();
    refuse = 'invalidFolder';
    await userEvent.click(screen.getByLabelText('bots.new'));
    await userEvent.type(screen.getByLabelText(/bots\.name/), 'a');
    await userEvent.click(screen.getByText('bots.create'));
    expect(await screen.findByText('bots.invalidFolder')).toBeInTheDocument();
    expect(screen.getByLabelText(/bots\.name/)).toHaveValue('a');
    expect(terminalStore.get().tabs).toHaveLength(0);
  });

  it('starts an open conversation again when the settings change', async () => {
    await open();
    await screen.findByText('ミナ');
    act(() => { botStore.openChat(mina); });
    const before = terminalStore.get().tabs[0];
    await act(() => botStore.update('mina', { ...mina, agent: 'codex' }));
    const { tabs, activeKey } = terminalStore.get();
    expect(tabs).toHaveLength(1);
    expect(tabs[0].key).not.toBe(before.key);
    expect(tabs[0].agent?.kind).toBe('codex');
    // Where the last conversation of a terminal is remembered
    expect(tabs[0].agent?.uid).not.toBe(before.agent?.uid);
    expect(activeKey).toBe(tabs[0].key);
  });

  it('does not interrupt an open conversation for a new name', async () => {
    await open();
    await screen.findByText('ミナ');
    act(() => { botStore.openChat(mina); });
    const { key } = terminalStore.get().tabs[0];
    await act(() => botStore.update('mina', { ...mina, name: 'ニナ' }));
    expect(terminalStore.get().tabs).toMatchObject([{ key, agent: { name: 'ニナ' } }]);
  });

  it('starts a conversation again that failed', async () => {
    await open();
    await screen.findByText('ミナ');
    act(() => { botStore.openChat(mina); });
    const { key } = terminalStore.get().tabs[0];
    act(() => { terminalStore.setActivity(key, { failed: true }); botStore.openChat(mina); });
    expect(terminalStore.get().tabs).toHaveLength(1);
    expect(terminalStore.get().tabs[0].key).not.toBe(key);
  });

  it('goes on with the conversation of a bot as the bot', async () => {
    await botStore.resume('claude', mina.dir, 'session');
    await botStore.resume('claude', mina.dir, 'an earlier one');
    expect(terminalStore.get().tabs.map(({ agent }) => agent?.bot)).toEqual(['mina', undefined]);
  });

  it('deletes only after a second press, and ends the conversation', async () => {
    await open();
    await screen.findByText('ミナ');
    act(() => { botStore.openChat(mina); botStore.select('mina'); botStore.ask('mina'); });
    await userEvent.click(await screen.findByText('bots.delete'));
    expect(calls('bot_delete')).toHaveLength(0);
    await userEvent.click(screen.getByText('bots.deleteConfirm'));
    await waitFor(() => expect(terminalStore.get().tabs).toHaveLength(0));
    expect(botStore.get().selected).toBeNull();
  });

  it('closes the terminal of a bot that is gone when the app starts, and no other', async () => {
    terminalStore.openBot({ ...mina, id: 'gone' });
    terminalStore.open('/other');
    render(<Screen />);
    await waitFor(() => expect(terminalStore.get().tabs.map(({ cwd }) => cwd)).toEqual(['/other']));
  });

  it('keeps the terminals when the bots cannot be read', async () => {
    terminalStore.openBot(mina);
    vi.mocked(invoke).mockRejectedValue('locked');
    await act(() => botStore.load());
    expect(terminalStore.get().tabs).toHaveLength(1);
    expect(botStore.get().error).toBe('locked');
  });

  it('opens the memory as a file and tells when the agent is silent', async () => {
    bots = [{ ...mina, agent: 'codex', chat: 'silent' }];
    const onOpenFile = vi.fn();
    await open(onOpenFile);
    await userEvent.click(await screen.findByText('ミナ'));
    expect(screen.getByText('bots.silent_codex')).toBeInTheDocument();
    await userEvent.click(screen.getByText('MEMORY.md'));
    expect(onOpenFile).toHaveBeenCalledWith('/home/bots/mina/MEMORY.md');
  });

  it('leaves bots out of a file for another computer', () => {
    terminalStore.openBot(mina);
    expect(JSON.parse(exportTerminals(terminalStore.get().tabs)).terminals).toEqual([]);
  });
});
