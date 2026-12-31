import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { invoke } from '@tauri-apps/api/core';
import type { Bot, BotItem, BotPage, BotProposal, BotSchedule } from '../../../api/botApi';
import { botStore } from '../../../utils/botStore';
import { exportTerminals } from '../../../utils/terminalFile';
import { terminalStore } from '../../../utils/terminalStore';
import BotDialog from '../BotDialog';
import BotHome from '../BotHome';
import BotMenuButton, { useBots } from '../BotMenu';
import BotProposalDialog from '../BotProposal';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('../../../utils/platform', () => ({ getPlatform: () => 'mac' }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }) }));

const mina: Bot = {
  id: 'mina', name: 'ミナ', agent: 'claude', model: '', effort: '', permission: 'ask', workDirs: '', dir: '/home/bots/mina', memoryLines: 2, chatSessionId: 'session', chat: 'closed', attention: 0, running: false,
};
const nothing: BotPage = { items: [], schedules: [], runs: [], history: [], allowed: [], commands: [] };
let page: BotPage;
let bots: Bot[];
let proposals: BotProposal[];
let refuse: string | undefined;
const calls = (command: string) => vi.mocked(invoke).mock.calls.filter(([name]) => name === command).map(([, args]) => args);

const Screen = ({ onOpenFile = () => {} }: { onOpenFile?: (path: string) => void }) => {
  useBots();
  return <><BotMenuButton /><BotHome onOpenFile={onOpenFile} /><BotDialog /><BotProposalDialog /></>;
};
const open = async (onOpenFile?: (path: string) => void) => {
  render(<Screen onOpenFile={onOpenFile} />);
  await waitFor(() => expect(botStore.get().bots).toBeDefined());
};
const openMenu = () => userEvent.click(screen.getByLabelText(/^bots\.title/));
/** Go to the page of the bot. */
const choose = async () => {
  await openMenu();
  await userEvent.click(await screen.findByRole('menuitem', { name: /ミナ/ }));
};

beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  botStore.reset();
  bots = [mina];
  page = nothing;
  proposals = [];
  refuse = undefined;
  vi.mocked(invoke).mockReset().mockImplementation(async (command, args) => {
    if (refuse && !['bots_list', 'bot_page', 'bot_proposals'].includes(command)) throw refuse;
    const { id, bot } = (args ?? {}) as { id: string; bot: Bot };
    if (command === 'bots_list') return bots;
    if (command === 'bot_page') return page;
    if (command === 'bot_proposals') return proposals;
    if (command === 'bot_allow_proposal' || command === 'bot_decline_proposal') {
      proposals = proposals.filter((other) => other.id !== (args as { proposal: number }).proposal);
      return 'mina';
    }
    if (command === 'bot_answer') return true;
    if (command === 'bot_create') bots = [...bots, { ...mina, ...bot, id, chatSessionId: '' }];
    if (command === 'bot_update') bots = bots.map((other) => (other.id === bot.id ? { ...other, ...bot } : other));
    if (command === 'bot_delete') bots = bots.filter((other) => other.id !== id);
    return undefined;
  });
});

describe('bots', () => {
  it('opens one conversation for each bot', async () => {
    await open();
    await choose();
    await userEvent.click(screen.getByText('bots.openChat'));
    const [tab] = terminalStore.get().tabs;
    expect(tab).toMatchObject({ cwd: '/home/bots/mina', agent: { bot: 'mina', kind: 'claude', sessionId: 'session', name: 'ミナ' } });
    terminalStore.open('/other');
    await userEvent.click(screen.getByText('bots.openChat'));
    expect(terminalStore.get().tabs).toHaveLength(2);
    expect(terminalStore.get().activeKey).toBe(tab.key);
  });

  it('tells in the header how much waits, also of bots without a conversation', async () => {
    bots = [{ ...mina, attention: 1 }, { ...mina, id: 'nina', name: 'ニナ', attention: 2, running: true }];
    await open();
    expect(screen.getByLabelText('bots.title (bots.attention)')).toHaveTextContent('3');
    await openMenu();
    expect(screen.getByRole('menuitem', { name: /ミナ/ })).toHaveTextContent('1');
    expect(screen.getByRole('menuitem', { name: /ニナ/ })).toContainElement(screen.getByLabelText('terminal.busy'));
    await userEvent.click(screen.getByRole('menuitem', { name: /ニナ/ }));
    expect(botStore.get().selected).toBe('nina');
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
  });

  it('makes a bot from its name alone and starts to talk', async () => {
    await open();
    await openMenu();
    await userEvent.click(screen.getByText('bots.new'));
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
    await openMenu();
    await userEvent.click(screen.getByText('bots.new'));
    await userEvent.type(screen.getByLabelText(/bots\.name/), 'a');
    await userEvent.click(screen.getByText('bots.create'));
    expect(await screen.findByText('bots.invalidFolder')).toBeInTheDocument();
    expect(screen.getByLabelText(/bots\.name/)).toHaveValue('a');
    expect(terminalStore.get().tabs).toHaveLength(0);
  });

  it('starts an open conversation again when the settings change', async () => {
    await open();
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
    act(() => { botStore.openChat(mina); });
    const { key } = terminalStore.get().tabs[0];
    await act(() => botStore.update('mina', { ...mina, name: 'ニナ' }));
    expect(terminalStore.get().tabs).toMatchObject([{ key, agent: { name: 'ニナ' } }]);
  });

  it('starts a conversation again that failed', async () => {
    await open();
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
    await choose();
    expect(screen.getByText('bots.silent_codex')).toBeInTheDocument();
    await userEvent.click(screen.getByText('MEMORY.md'));
    expect(onOpenFile).toHaveBeenCalledWith('/home/bots/mina/MEMORY.md');
  });

  const item: BotItem = { number: 3, title: 'Report', description: '', status: 'needs-you', note: '', updatedAt: 1, question: { id: 7, text: 'To whom?', options: ['Team', 'All'], recommended: 0 }, untold: false, events: [] };
  const show = async () => {
    await open();
    await choose();
  };

  it('answers a question with one press, and opens the conversation that waits for it', async () => {
    bots = [{ ...mina, attention: 1 }];
    page = { ...nothing, items: [item] };
    await show();
    await userEvent.click(await screen.findByText('All'));
    expect(calls('bot_answer')).toEqual([{ id: 'mina', question: 7, text: 'All' }]);
    expect(terminalStore.get().tabs[0].agent?.bot).toBe('mina');
  });

  it('keeps a written answer that could not be given', async () => {
    page = { ...nothing, items: [item] };
    await show();
    await userEvent.type(await screen.findByLabelText('bots.answerWords'), 'Only Ken');
    refuse = 'answeredAlready';
    await userEvent.click(screen.getByText('bots.answer'));
    expect(await screen.findByText('bots.answeredAlready')).toBeInTheDocument();
    expect(screen.getByLabelText('bots.answerWords')).toHaveValue('Only Ken');
  });

  it('adds a schedule, and changes one without losing its cron', async () => {
    const schedule: BotSchedule = { id: 5, title: 'Odd', prompt: 'look', cron: '*/20 8-10 * * *', enabled: false, byBot: true, nextAt: null, failures: 0 };
    page = { ...nothing, schedules: [schedule] };
    await show();
    await userEvent.click(await screen.findByText('Odd'));
    await userEvent.click(screen.getByText('claude.save'));
    await waitFor(() => expect(calls('bot_save_schedule')).toEqual([{ id: 'mina', schedule: 5, title: 'Odd', prompt: 'look', cron: '*/20 8-10 * * *', enabled: false }]));
    await userEvent.click(screen.getByText('bots.newSchedule'));
    await userEvent.type(await screen.findByLabelText(/bots\.scheduleTitle/), 'Morning');
    await userEvent.type(screen.getByLabelText(/bots\.schedulePrompt/), 'read mail');
    await userEvent.click(screen.getByText('claude.save'));
    await waitFor(() => expect(calls('bot_save_schedule')[1]).toEqual({ id: 'mina', schedule: null, title: 'Morning', prompt: 'read mail', cron: '0 9 * * 1-5', enabled: true }));
  });

  it('lets the user allow what a run could not use, but not everything', async () => {
    page = { ...nothing, runs: [{ id: 9, scheduleId: 5, title: 'Morning', dueAt: 1, status: 'done', result: 'All fine', startedAt: 1, endedAt: 60, denied: [['WebFetch', '', true], ['Bash', 'rm a', false]] }] };
    await show();
    await userEvent.click(await screen.findByText('Morning'));
    expect(screen.getByText('All fine')).toBeInTheDocument();
    await userEvent.click(screen.getByText('bots.allow'));
    expect(calls('bot_allow_tool')).toEqual([{ id: 'mina', tool: 'WebFetch', allow: true }]);
  });

  it('undoes a change of the memory', async () => {
    page = { ...nothing, history: [{ id: 4, cause: 'bot', added: ['- likes cats'], removed: [], restored: [], secret: false, at: 1 }] };
    await show();
    await userEvent.click(await screen.findByText('bots.showHistory'));
    expect(screen.getByText(/likes cats/)).toBeInTheDocument();
    await userEvent.click(screen.getByText('bots.undo'));
    expect(calls('bot_undo_memory')).toEqual([{ id: 'mina', change: 4 }]);
  });

  it('leaves bots out of a file for another computer', () => {
    terminalStore.openBot(mina);
    expect(JSON.parse(exportTerminals(terminalStore.get().tabs)).terminals).toEqual([]);
  });

  it('registers commands for the runs, and allows a changed one again', async () => {
    page = { ...nothing, commands: [{ id: 1, command: '/bin/a', changed: false }, { id: 2, command: '/bin/b', changed: true }] };
    await open();
    await choose();
    await userEvent.click(await screen.findByText('bots.commandAgain'));
    await userEvent.type(screen.getByLabelText(/^bots\.command/, { selector: 'input' }), '/bin/c x');
    await userEvent.click(screen.getByText('bots.commandAdd'));
    expect(calls('bot_add_command')).toEqual([{ id: 'mina', command: '/bin/b' }, { id: 'mina', command: '/bin/c x' }]);
    await userEvent.click(screen.getAllByText('bots.disallow')[0]);
    expect(calls('bot_remove_command')).toEqual([{ id: 'mina', command: 1 }]);
  });

  it('shows all of a proposal, and does it only when the user allows it', async () => {
    const plan = { bot: '', name: '台帳', role: '更新する', agent: 'claude' as const, model: 'sonnet', effort: '', workDirs: '/work', reason: '毎朝のため', commands: ['/bin/a b'], schedules: [{ id: null, title: '朝', prompt: '動かす', cron: '5 9 * * *' }] };
    const old: BotSchedule = { id: 4, title: '前の題名', prompt: '前の頼み', cron: '0 8 * * *', enabled: true, byBot: false, nextAt: null, failures: 0 };
    proposals = [
      { id: 1, plan, botName: null, before: [null], known: [null], at: 0 },
      { id: 2, plan: { ...plan, bot: 'mina', commands: [], schedules: [{ ...plan.schedules[0], id: 4 }] }, botName: 'ミナ', before: [old], known: [], at: 0 },
    ];
    await open();
    expect(screen.getByLabelText('bots.title (bots.attention)')).toHaveTextContent('2');
    await openMenu();
    await userEvent.click(screen.getByRole('menuitem', { name: /台帳/ }));
    const dialog = await screen.findByRole('dialog');
    for (const text of ['台帳', '更新する', '/work', '毎朝のため', '/bin/a b', '朝', '動かす', 'Claude Code · sonnet', 'bots.permission_ask', 'bots.proposalCommands']) expect(dialog).toHaveTextContent(text);
    await userEvent.click(screen.getByText('bots.proposalLater'));
    expect(calls('bot_allow_proposal')).toEqual([]);

    act(() => botStore.look(1));
    await waitFor(() => expect(screen.getByText('bots.proposalAllow')).toBeEnabled());
    await userEvent.dblClick(screen.getByText('bots.proposalAllow'));
    await waitFor(() => expect(botStore.get().selected).toBe('mina'));
    // A second click must not allow the next one
    expect(calls('bot_allow_proposal')).toEqual([{ proposal: 1, id: expect.any(String) }]);
    expect(botStore.get().proposal).toBeNull();

    act(() => botStore.look(2));
    expect(await screen.findByText(/前の頼み/)).toBeInTheDocument();
    await userEvent.click(screen.getByText('bots.proposalDecline'));
    expect(calls('bot_decline_proposal')).toEqual([{ proposal: 2 }]);
  });

  it('does not let a proposal be allowed before all of it was in sight', async () => {
    proposals = [{ id: 1, plan: { bot: 'mina', name: '', role: '', agent: 'claude', model: '', effort: '', workDirs: '', reason: 'r', commands: ['/bin/a', '/bin/b'], schedules: [] }, botName: 'ミナ', before: [], known: [true, false], at: 0 }];
    const height = vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(900);
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(300);
    await open();
    act(() => botStore.look(1));
    const allow = await screen.findByText('bots.proposalAllow');
    await act(() => new Promise((done) => { requestAnimationFrame(() => done(undefined)); }));
    expect(allow).toBeDisabled();
    expect(screen.getByText('bots.proposalKnown')).toBeInTheDocument();
    expect(screen.getByText('bots.proposalKnownChanged')).toBeInTheDocument();
    const box = screen.getByText('/bin/a').closest('.MuiDialogContent-root') as HTMLElement;
    box.scrollTop = 300;
    fireEvent.scroll(box);
    expect(allow).toBeDisabled();
    box.scrollTop = 600;
    fireEvent.scroll(box);
    expect(allow).toBeEnabled();
    height.mockRestore();
    vi.restoreAllMocks();
  });
});
