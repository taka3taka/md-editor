import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import HistoryDialog from '../HistoryDialog';
import { terminalStore } from '../../../utils/terminalStore';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../../../hooks/useOverlayTitleBar', () => ({ useOverlayTitleBar: () => false }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }) }));

const session = (id: string, title: string, more = {}) => ({
  kind: 'claude', id: `${id}1234567-89ab-cdef-0123-456789abcdef`, title, cwd: '/dev/app', modified: 1, automatic: false, excerpt: null, at: null, ...more,
});
const entry = (at: number, kind: string, text: string, name: string | null = null) => ({ at, kind, name, text, cut: false, time: null });

type Args = { after?: number | null; before?: number | null; cwd?: string | null };
const answers: Record<string, (args: Args) => unknown> = {
  history_projects: () => [
    { cwd: '/dev/app', held: 2, automatic: 1, modified: 2 },
    { cwd: '/dev/runs', held: 0, automatic: 5, modified: 1 },
  ],
  history_sessions: () => ({ exists: true, sessions: [session('0', 'Newest'), session('1', 'Older'), session('2', 'Run', { automatic: true })] }),
  history_search: () => [session('1', 'Older', { at: 50, excerpt: 'the relay is here' })],
  history_find: () => [{ at: 50, excerpt: 'relay' }],
  history_page: ({ before, after }) => {
    if (before === 50) return { entries: [entry(40, 'user', 'before it')], start: 40, end: 50, before: true, after: true };
    if (after === 50) return { entries: [entry(50, 'assistant', 'the **relay**')], start: 50, end: 60, before: true, after: false };
    return { entries: [entry(1, 'user', 'my question'), entry(2, 'tool', 'ls -l', 'Bash'), entry(3, 'result', 'a file'), entry(4, 'assistant', 'my answer')], start: 0, end: 5, before: false, after: false };
  },
};

beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  vi.mocked(invoke).mockReset().mockImplementation((command, args) => Promise.resolve(answers[command]?.(args as Args)));
  render(<HistoryDialog />);
  act(() => { terminalStore.setHistory(true); });
});

describe('HistoryDialog', () => {
  it('goes from the folders to a conversation and on with it', async () => {
    fireEvent.click(await screen.findByText('app'));
    expect(await screen.findByText('my answer')).toBeInTheDocument();
    expect(screen.getByText('my question')).toBeInTheDocument();
    // What was done in between is folded
    expect(screen.queryByText('ls -l')).toBeNull();
    fireEvent.click(screen.getByText(/history.done/));
    expect(screen.getByText('ls -l')).toBeInTheDocument();
    fireEvent.click(screen.getByText('history.resume'));
    expect(terminalStore.get()).toMatchObject({ history: false, tabs: [{ cwd: '/dev/app', agent: { kind: 'claude', sessionId: session('0', '').id } }] });
    // It is open now, so there is no second terminal for it
    act(() => { terminalStore.resume('claude', '/dev/app', session('0', '').id); });
    expect(terminalStore.get().tabs).toHaveLength(1);
  });

  it('shows automatic runs only when asked to', async () => {
    await screen.findByText('app');
    expect(screen.queryByText('runs')).toBeNull();
    fireEvent.click(screen.getByRole('checkbox'));
    expect(screen.getByText('runs')).toBeInTheDocument();
  });

  it('searches all folders and opens the place that was found', async () => {
    fireEvent.change(await screen.findByLabelText('history.searchAll'), { target: { value: 'relay' } });
    fireEvent.click(await screen.findByText('the relay is here'));
    expect(invoke).toHaveBeenCalledWith('history_search', { kinds: ['claude'], cwd: null, search: 'relay', automatic: false });
    expect(await screen.findByText('before it')).toBeInTheDocument();
    expect(screen.getByText('relay').tagName).toBe('STRONG');
    await waitFor(() => expect(screen.getByText('1/1')).toBeInTheDocument());
    // Back to what was found
    fireEvent.click(screen.getByLabelText('history.back'));
    expect(screen.getByText('the relay is here')).toBeInTheDocument();
  });
});
