import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import TerminalPanel, { focusTerminal } from '../TerminalPanel';
import type { Bot } from '../../api/botApi';
import { botStore } from '../../utils/botStore';
import { GROUPINGS } from '../../utils/terminalGroups';
import { agentOptionsOf, initialState, terminalStore, type TerminalTab } from '../../utils/terminalStore';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve('bash')) }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'ja' } }) }));
const { emit } = vi.hoisted(() => ({ emit: vi.fn(() => Promise.resolve()) }));
vi.mock('@tauri-apps/api/event', () => ({ emit, listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('../TerminalView', () => ({ default: () => null }));
vi.mock('../AgentLaunchDialog', () => ({ default: () => null }));

const KEY = 'mdviewer.terminalListWidth';

const drag = async (to: number) => {
  await act(async () => { render(<TerminalPanel />); });
  const list = screen.getByTestId('terminal-list-resize-handle').parentElement!;
  Object.defineProperty(list.parentElement!, 'clientWidth', { value: 600 });
  fireEvent.mouseDown(screen.getByTestId('terminal-list-resize-handle'), { clientX: 500 });
  fireEvent.mouseMove(document, { clientX: to });
  fireEvent.mouseUp(document);
  return list;
};

it('folds a group from its heading without ending the terminals', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  terminalStore.open('/dev/b');
  terminalStore.setGroupBy('cwd');
  await act(async () => { render(<TerminalPanel />); });
  expect(screen.getAllByRole('tab')).toHaveLength(2);
  fireEvent.click(screen.getByRole('button', { name: /^a\s*1$/ }));
  expect(screen.getAllByRole('tab').map((tab) => tab.lastChild?.textContent)).toEqual(['2']);
  expect(screen.getAllByTestId('terminal-cell')).toHaveLength(2);
  act(() => terminalStore.reset());
});

it('folds and opens all groups, and leaves those of another grouping alone', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  terminalStore.open('/dev/b');
  terminalStore.setGroupBy('cwd');
  await act(async () => { render(<TerminalPanel />); });
  const button = (name: string) => screen.getByRole('button', { name });
  expect(button('terminal.openGroups')).toBeDisabled();
  fireEvent.click(button('terminal.foldGroups'));
  expect(screen.queryAllByRole('tab')).toHaveLength(0);
  expect(button('terminal.foldGroups')).toBeDisabled();
  act(() => terminalStore.setGroupBy('project'));
  expect(screen.getAllByRole('tab')).toHaveLength(2);
  fireEvent.click(button('terminal.foldGroups'));
  fireEvent.click(button('terminal.openGroups'));
  expect(screen.getAllByRole('tab')).toHaveLength(2);
  act(() => terminalStore.setGroupBy('cwd'));
  expect(screen.queryAllByRole('tab')).toHaveLength(0);
  act(() => terminalStore.setGroupBy('none'));
  expect(screen.queryByRole('button', { name: 'terminal.foldGroups' })).toBeNull();
  act(() => terminalStore.reset());
});

it('shows when the terminals were used, the latest first in their group', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  terminalStore.open('/dev/b');
  terminalStore.open('/dev/a');
  const [first, , third] = terminalStore.get().tabs.map((tab) => tab.key);
  const at = (hour: number) => new Date(2020, 4, 6, hour, 30).getTime();
  act(() => {
    terminalStore.get().tabs.forEach((tab, index) => terminalStore.setUpdated(tab.key, at(8 + index)));
    terminalStore.setGroupBy('cwd');
  });
  await act(async () => { render(<TerminalPanel />); });
  const numbers = () => screen.getAllByRole('tab').map((tab) => tab.lastChild?.textContent);
  expect(numbers()).toEqual(['3', '1', '2']);
  expect(screen.getAllByText('2020/5/6')).toHaveLength(3);
  act(() => terminalStore.setUpdated(first, at(12)));
  expect(numbers()).toEqual(['1', '3', '2']);
  act(() => { terminalStore.setGroupBy('none'); terminalStore.setUpdated(third, at(11)); });
  expect(numbers()).toEqual(['1', '3', '2']);
  act(() => terminalStore.reset());
});

it('keeps the bots below the list, whatever it is grouped by', async () => {
  const bot = (id: string, name: string) => ({ id, name, agent: 'claude', dir: `/bots/${id}`, chatSessionId: '', attention: 0, chat: 'closed' }) as unknown as Bot;
  vi.mocked(invoke).mockImplementation((command) => Promise.resolve(command === 'bots_list' ? [bot('j', 'Jack'), bot('k', 'Kate')] : command === 'bot_proposals' ? [] : 'bash'));
  terminalStore.reset();
  terminalStore.open('/dev/a');
  terminalStore.openBot(bot('j', 'Jack'));
  await act(async () => { await botStore.load(); });
  await act(async () => { render(<TerminalPanel />); });
  const below = () => within(screen.getByTestId('terminal-list-below'));
  for (const by of GROUPINGS) {
    act(() => terminalStore.setGroupBy(by));
    expect(below().getAllByRole('tab')).toHaveLength(1);
    expect(below().getByRole('tab')).toHaveTextContent('Jack');
    expect(screen.getAllByRole('tab')).toHaveLength(2);
    expect(below().getByRole('button', { name: /^bots\.title\s*2$/ })).toBeInTheDocument();
  }
  fireEvent.click(below().getByText('Kate'));
  expect(botStore.get().selected).toBe('k');
  act(() => terminalStore.setGroupBy('cwd'));
  fireEvent.click(screen.getByRole('button', { name: 'terminal.foldGroups' }));
  expect(screen.getAllByRole('tab').map((tab) => tab.lastChild?.textContent)).toEqual(['2']);
  act(() => { botStore.reset(); terminalStore.reset(); });
});

it('names the days', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  terminalStore.open('/dev/b');
  const noon = new Date();
  noon.setHours(12, 0, 0, 0);
  const day = noon.getTime() - 3 * 86_400_000;
  act(() => { terminalStore.setGroupBy('date'); terminalStore.setUpdated(terminalStore.get().tabs[0].key, day); });
  await act(async () => { render(<TerminalPanel />); });
  expect(screen.getByRole('button', { name: /^terminal\.days\.today\s*1$/ })).toBeInTheDocument();
  expect(screen.getByRole('button', { name: new RegExp(`${new Date(day).getDate()}.*1$`) })).toBeInTheDocument();
  act(() => terminalStore.reset());
});

it('goes to the left of the files and back', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  await act(async () => { render(<TerminalPanel />); });
  expect(screen.queryByRole('button', { name: 'terminal.swap' })).toBeNull();
  act(() => terminalStore.setPosition('right'));
  const panel = document.querySelector('.terminal-panel');
  expect(panel).toHaveStyle({ order: '0' });
  fireEvent.click(screen.getByRole('button', { name: 'terminal.swap' }));
  expect(panel).toHaveStyle({ order: '-1', flexDirection: 'row-reverse' });
  // The list is on the outside, and gets wider to the right
  const list = screen.getByTestId('terminal-list-resize-handle').parentElement!;
  expect(list.parentElement).toHaveStyle({ flexDirection: 'row-reverse' });
  Object.defineProperty(list.parentElement!, 'clientWidth', { value: 600 });
  fireEvent.mouseDown(screen.getByTestId('terminal-list-resize-handle'), { clientX: 200 });
  fireEvent.mouseMove(document, { clientX: 250 });
  fireEvent.mouseUp(document);
  expect(list).toHaveStyle({ width: '250px' });
  localStorage.removeItem('mdviewer.terminalListWidth');
  expect(initialState().swapped).toBe(true);
  fireEvent.click(screen.getByRole('button', { name: 'terminal.swap' }));
  expect(panel).toHaveStyle({ order: '0' });
  act(() => terminalStore.reset());
});

it('shows a spinner for the terminals that work, also on a folded group', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  terminalStore.open('/dev/b');
  terminalStore.setGroupBy('cwd');
  await act(async () => { render(<TerminalPanel />); });
  expect(screen.queryByLabelText('terminal.busy')).toBeNull();
  act(() => terminalStore.setActivity(terminalStore.get().tabs[0].key, { busy: true }));
  const [a, b] = screen.getAllByRole('tab');
  expect(a).toContainElement(screen.getByLabelText('terminal.busy'));
  expect(b).toHaveAttribute('aria-busy', 'false');
  const heading = screen.getByRole('button', { name: /^a/ });
  fireEvent.click(heading);
  expect(heading).toContainElement(screen.getByLabelText('terminal.busy'));
  act(() => terminalStore.reset());
});

describe('TerminalPanel list width', () => {
  beforeEach(() => {
    localStorage.clear();
    terminalStore.reset();
    terminalStore.open('/work');
  });
  afterEach(() => terminalStore.reset());

  it('follows the drag and is remembered', async () => {
    const list = await drag(440);
    expect(list).toHaveStyle({ width: '260px' });
    expect(localStorage.getItem(KEY)).toBe('260');
  });

  it('leaves room for the terminal and stays readable', async () => {
    await drag(-1000);
    expect(localStorage.getItem(KEY)).toBe('440');
    fireEvent.mouseDown(screen.getByTestId('terminal-list-resize-handle'), { clientX: 0 });
    fireEvent.mouseMove(document, { clientX: 2000 });
    fireEvent.mouseUp(document);
    expect(localStorage.getItem(KEY)).toBe('80');
  });
});

describe('TerminalPanel heading', () => {
  afterEach(() => { terminalStore.reset(); localStorage.clear(); });

  it('lies in the header when the panel starts right below it', async () => {
    terminalStore.reset();
    terminalStore.open('/work');
    const headerSlot = document.body.appendChild(document.createElement('div'));
    await act(async () => { render(<TerminalPanel headerSlot={headerSlot} />); });
    expect(headerSlot).toBeEmptyDOMElement();
    act(() => terminalStore.setPosition('right'));
    expect(headerSlot).toContainElement(screen.getByTestId('terminal-heading'));
    // As wide as the panel below
    expect(screen.getByTestId('terminal-heading')).toHaveStyle({ width: '480px' });
    act(() => { terminalStore.setPosition('bottom'); terminalStore.setViewerHidden(true); });
    expect(headerSlot).toContainElement(screen.getByTestId('terminal-heading'));
    act(() => terminalStore.setViewerHidden(false));
    expect(headerSlot).toBeEmptyDOMElement();
    headerSlot.remove();
  });
});

it('names the folder the terminal on screen started in and the first added one', async () => {
  terminalStore.reset();
  terminalStore.openAgent('claude', '/dev/a', { ...agentOptionsOf({} as TerminalTab), addDirs: '\n /dev/b/ \n/dev/c' });
  await act(async () => { render(<TerminalPanel />); });
  const heading = screen.getByTestId('terminal-heading');
  expect(within(heading).getByLabelText('terminal.startDir: /dev/a')).toHaveTextContent('/dev/a');
  expect(within(heading).getByLabelText('terminal.addedDir: /dev/b/')).toHaveTextContent('/dev/b/');
  act(() => terminalStore.open('/dev/d'));
  expect(within(heading).getByLabelText('terminal.startDir: /dev/d')).toBeInTheDocument();
  expect(within(heading).queryByLabelText(/addedDir/)).toBeNull();
  act(() => terminalStore.reset());
});

it('asks before it ends a terminal', async () => {
  terminalStore.reset();
  terminalStore.openAgent('claude', '/dev/a', agentOptionsOf({} as TerminalTab));
  const { key } = terminalStore.get().tabs[0];
  terminalStore.setActivity(key, { busy: true });
  await act(async () => { render(<TerminalPanel />); });
  fireEvent.click(screen.getByLabelText('terminal.close'));
  expect(screen.getByText('terminal.closeBusy')).toBeInTheDocument();
  expect(screen.getByText('terminal.closeAgent')).toBeInTheDocument();
  const cancel = screen.getByRole('button', { name: 'claude.cancel' });
  expect(cancel).toHaveFocus();
  fireEvent.click(cancel);
  expect(terminalStore.get().tabs).toHaveLength(1);
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  fireEvent.click(screen.getByLabelText('terminal.close'));
  fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'terminal.close' }));
  expect(terminalStore.get().tabs).toHaveLength(0);
});

it('opens the note of the project of a terminal', async () => {
  const mock = vi.mocked(invoke);
  mock.mockImplementation(async (command, args) => (command === 'project_notes'
    ? (args as { terminals: string[][] }).terminals.map((dirs) => (dirs.includes('/dev/a') ? '/notes/a.md' : null)) : 'bash'));
  terminalStore.reset();
  terminalStore.open('/dev/a');
  terminalStore.open('/dev/b');
  await act(async () => { render(<TerminalPanel />); });
  // The terminal in front has none, so the button is only in the row of the other
  const buttons = () => screen.getAllByRole('button', { name: 'terminal.note' });
  expect(buttons()).toHaveLength(1);
  fireEvent.click(buttons()[0]);
  expect(emit).toHaveBeenCalledWith('open-file', { file_path: '/notes/a.md', show: true });
  expect(terminalStore.get().activeKey).toBe(terminalStore.get().tabs[1].key);
  act(() => terminalStore.select(terminalStore.get().tabs[0].key));
  expect(buttons()).toHaveLength(2);
  act(() => terminalStore.reset());
  mock.mockImplementation(() => Promise.resolve('bash'));
});

it('gives the keyboard to the terminal in front, but takes it from no other field', () => {
  document.body.innerHTML = '<input id="other"><div class="monaco-editor"><textarea id="editor"></textarea></div><div class="terminal-panel"><div><textarea></textarea></div><div data-active="true"><textarea id="front"></textarea></div></div>';
  const field = (id: string) => document.getElementById(id)!;
  Object.defineProperty(field('front'), 'offsetParent', { value: document.body });
  field('other').focus();
  focusTerminal();
  expect(document.activeElement).toBe(field('other'));
  field('editor').focus();
  focusTerminal();
  expect(document.activeElement).toBe(field('front'));
  document.body.innerHTML = '';
});

it('puts away only the list, and keeps it so at the next start', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  await act(async () => { render(<TerminalPanel />); });
  fireEvent.click(screen.getByLabelText('terminal.hideList'));
  expect(screen.queryByRole('tab')).toBeNull();
  expect(screen.getByTestId('terminal-cell')).toBeInTheDocument();
  expect(initialState().listHidden).toBe(true);
  fireEvent.click(screen.getByLabelText('terminal.showList'));
  expect(screen.getByRole('tab')).toBeInTheDocument();
  expect(initialState().listHidden).toBe(false);
  act(() => terminalStore.reset());
});

it('puts away only the terminal, which a click in the list brings back', async () => {
  terminalStore.reset();
  terminalStore.open('/dev/a');
  await act(async () => { render(<TerminalPanel />); });
  fireEvent.click(screen.getByLabelText('terminal.hide'));
  // It keeps running
  expect(screen.getByTestId('terminal-cell')).not.toBeVisible();
  expect(screen.getByRole('tab')).toBeVisible();
  fireEvent.click(screen.getByRole('tab'));
  expect(screen.getByTestId('terminal-cell')).toBeVisible();
  // There is always a terminal to begin with
  fireEvent.click(screen.getByLabelText('terminal.hide'));
  expect(initialState().screenHidden).toBe(false);
  act(() => terminalStore.reset());
});
