import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import CreateButton, { MadeNotice } from '../CreateButton';
import type { Made } from '../../api/createApi';
import { folderNameOf } from '../../utils/createRequest';
import { exportTerminals } from '../../utils/terminalFile';
import { saveAgentOptions, loadAgentOptions, terminalStore } from '../../utils/terminalStore';

const changed = vi.hoisted(() => ({ tell: () => {} }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn((_: string, handler: () => void) => { changed.tell = handler; return Promise.resolve(() => {}); }) }));
vi.mock('../../utils/platform', () => ({ getPlatform: () => 'mac' }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string, values?: { title?: string }) => (values?.title ? `${key} ${values.title}` : key), i18n: { language: 'en' } }) }));

let made: Made[];
let refuse: string | undefined;
beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  made = [];
  refuse = undefined;
  vi.mocked(invoke).mockReset().mockImplementation(async (command) => {
    if (command === 'create_settings') return { folder: '/works', addDirs: '/sites', rules: 'be careful' };
    if (command === 'create_folder') { if (refuse) throw refuse; return '/works/a'; }
    if (command === 'made_list') return made;
    return undefined;
  });
});

const ask = async (what: string) => {
  render(<CreateButton />);
  fireEvent.click(screen.getByLabelText('create.title'));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('made_list'));
  fireEvent.change(screen.getByLabelText('create.what'), { target: { value: what } });
};

describe('CreateButton', () => {
  it('starts Claude Code in a new folder and tells it what to make', async () => {
    saveAgentOptions('claude', { ...loadAgentOptions('claude'), model: 'opus', permissionMode: 'auto', addDirs: '/other', systemPrompt: 'x', extraArgs: '--y' });
    await ask('');
    expect(screen.getByText('create.start')).toBeDisabled();
    fireEvent.change(screen.getByLabelText('create.what'), { target: { value: '備品の表\n貸した日も' } });
    fireEvent.click(screen.getByText('create.site'));
    await waitFor(() => expect(screen.getByText('create.start')).toBeEnabled());
    fireEvent.click(screen.getByText('create.start'));
    await waitFor(() => expect(terminalStore.get().tabs).toHaveLength(1));
    const { cwd, agent } = terminalStore.get().tabs[0];
    expect(cwd).toBe('/works/a');
    expect(agent).toMatchObject({ kind: 'claude', name: '備品の表', model: 'opus', permissionMode: 'auto', addDirs: '/sites', systemPrompt: '', extraArgs: '' });
    for (const part of ['種類: サイト', '備品の表\n貸した日も', 'be careful', 'report_made']) expect(agent?.firstPrompt).toContain(part);
    // What was asked for is not in a file for others
    expect(exportTerminals(terminalStore.get().tabs)).not.toContain('be careful');
  });

  it('keeps what was typed when there can be no folder', async () => {
    refuse = 'no room';
    await ask('a');
    await waitFor(() => expect(screen.getByText('create.start')).toBeEnabled());
    fireEvent.click(screen.getByText('create.start'));
    expect(await screen.findByText('no room')).toBeInTheDocument();
    expect(screen.getByLabelText('create.what')).toHaveValue('a');
    expect(terminalStore.get().tabs).toHaveLength(0);
  });

  it('tells once what was made, and opens it', async () => {
    render(<MadeNotice />);
    await act(async () => { changed.tell(); });
    made = [{ id: 3, title: 'Slides', url: '', path: '/works/a/s.html', at: 0, folder: '/works/a' }];
    await act(async () => { changed.tell(); });
    expect(await screen.findByText('create.done Slides')).toBeInTheDocument();
    fireEvent.click(screen.getByText('create.open'));
    expect(invoke).toHaveBeenCalledWith('made_open', { id: 3 });
    await waitFor(() => expect(screen.queryByText('create.done Slides')).toBeNull());
    await act(async () => { changed.tell(); });
    expect(screen.queryByText('create.done Slides')).toBeNull();
  });

  it('names the folder after the day and the request', () => {
    expect(folderNameOf(' 備品の表 \nx', new Date(2027, 0, 2))).toBe('20270102-備品の表');
  });
});
