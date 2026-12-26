import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import TerminalImportDialog from '../TerminalImportDialog';
import { terminalStore } from '../../utils/terminalStore';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const t = vi.hoisted(() => (key: string, values?: { count?: number }) => (values?.count === undefined ? key : `${key} ${values.count}`));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t }) }));

beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  vi.mocked(invoke).mockImplementation((_command, args) =>
    ((args as { path: string }).path === '/gone' ? Promise.reject(new Error('no folder')) : Promise.resolve([])));
});

const load = async (content: string) => {
  render(<TerminalImportDialog />);
  await act(async () => { terminalStore.setTransfer({ content }); });
};

it('starts only what is chosen, after showing how it would run', async () => {
  await load(JSON.stringify({
    type: 'md-editor-terminals',
    version: 1,
    terminals: [
      { kind: 'claude', cwd: '/a', options: { extraArgs: '--settings x.json', remoteControl: true } },
      { kind: 'codex', cwd: '/b' },
      { kind: 'claude', cwd: '/gone' },
      { kind: 'claude', cwd: '\\\\server\\share' },
    ],
  }));
  expect(terminalStore.get().tabs).toHaveLength(0);
  expect(screen.getByText(/--settings x\.json/)).toBeInTheDocument();
  expect(screen.getByText('claude.remoteControl')).toBeInTheDocument();
  const boxes = screen.getAllByRole('checkbox');
  expect(boxes[2]).toBeDisabled();
  expect(boxes[2]).not.toBeChecked();
  expect(boxes[3]).toBeDisabled();
  expect(vi.mocked(invoke).mock.calls.map(([, args]) => (args as { path: string }).path)).toEqual(['/a', '/b', '/gone']);
  // Has arguments, so it is not chosen by itself
  expect(boxes[0]).not.toBeChecked();
  fireEvent.click(screen.getByText('terminal.importStart 1'));
  expect(terminalStore.get().tabs.map((tab) => tab.cwd)).toEqual(['/b']);
  expect(terminalStore.get().transfer).toBeNull();
});

it('says when the file is something else', async () => {
  await load('{}');
  expect(screen.getByText('terminal.importInvalid')).toBeInTheDocument();
});
