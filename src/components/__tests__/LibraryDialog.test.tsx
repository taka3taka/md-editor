import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';
import LibraryDialog from '../LibraryDialog';
import { terminalStore } from '../../utils/terminalStore';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn() }));
vi.mock('../../utils/platform', () => ({ getPlatform: () => 'mac' }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn(async () => {}) }));
const i18n = vi.hoisted(() => ({ t: (key: string) => key, i18n: { language: 'en' } }));
vi.mock('react-i18next', () => ({ useTranslation: () => i18n }));

const site = { category: 'tools', summary: 'lends things', status: 'live', lastCommitAt: null, updatedAt: '2027-01-01T00:00:00Z', folders: [] as string[] };
let refuse: string | undefined;
let linked: string[];
beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  refuse = undefined;
  linked = ['sites', 'files'];
  vi.mocked(openUrl).mockClear();
  vi.mocked(invoke).mockReset().mockImplementation(async (command) => {
    if (command === 'links') return ['sites', 'files', 'notes'].map((kind) => ({ kind, base: 'https://s.example', user: linked.includes(kind) ? 'T' : '' }));
    if (command === 'made_list') return [{ id: 1, title: 'Known', url: 'https://a.example', path: '', at: 1, folder: '' }, { id: 2, title: 'Slides', url: '', path: '/works/x/s.html', at: 2, folder: '/works/x' }];
    if (refuse) throw refuse;
    if (command === 'library_sites') return [
      { ...site, slug: 'a', name: 'Lending', links: [{ label: 'web', url: 'https://a.example/' }], folders: ['/dev/a', '/dev/b'], page: 'https://l.example/apps/a' },
      { ...site, slug: 'b', name: 'Other', status: 'ended', summary: '', links: [{ label: 'bad', url: 'javascript:alert(1)' }], page: 'https://l.example/apps/b' },
    ];
    if (command === 'library_files') return { files: [{ path: 'docs/r.html', displayName: 'Report', sizeBytes: 2048, isShared: false, updatedAt: '2027-01-01T00:00:00Z', page: 'https://f.example/admin?dir=docs' }], total: 5 };
    if (command === 'create_settings') return { folder: '/works', addDirs: '/sites', rules: 'use the skill' };
    if (command === 'create_folder') return '/works/new';
    return undefined;
  });
});
const show = async () => { const close = vi.fn(); await act(async () => { render(<LibraryDialog onClose={close} onCreate={() => {}} />); }); return close; };
const ask = async (at: number) => {
  fireEvent.click(screen.getAllByLabelText('library.change')[at]);
  fireEvent.change(screen.getByLabelText('library.what'), { target: { value: 'bigger letters' } });
  fireEvent.click(screen.getByText('library.start'));
  await waitFor(() => expect(terminalStore.get().tabs).toHaveLength(1));
  return terminalStore.get().tabs[0];
};

it('lists the sites, opens them, and has one changed where it is', async () => {
  const close = await show();
  // It is in the other list already
  expect(screen.queryByText('Known')).toBeNull();
  fireEvent.click(screen.getByText('Lending'));
  expect(openUrl).toHaveBeenLastCalledWith('https://a.example/');
  // Only addresses of the web are opened
  fireEvent.click(screen.getByText('Other'));
  expect(openUrl).toHaveBeenLastCalledWith('https://l.example/apps/b');
  expect(screen.getByRole('button', { name: 'library.noFolder' })).toBeDisabled();
  const { cwd, agent } = await ask(0);
  expect(cwd).toBe('/dev/a');
  expect(agent).toMatchObject({ kind: 'claude', name: 'Lending', addDirs: '/dev/b' });
  expect(agent?.firstPrompt).toContain('bigger letters');
  expect(agent?.firstPrompt).not.toContain('use the skill');
  // The agent has its own ways to what is not linked
  expect(agent?.firstPrompt).toContain('連携していないサービス: leafnote。');
  await waitFor(() => expect(close).toHaveBeenCalled());
});

it('lists the files, and has one changed in a new folder', async () => {
  await show();
  await act(async () => { fireEvent.click(screen.getByRole('tab', { name: 'library.files' })); });
  expect(screen.getByText('Slides')).toBeInTheDocument();
  expect(screen.getByText('library.left')).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText('library.search'), { target: { value: 'docs report' } });
  expect(screen.queryByText('Slides')).toBeNull();
  const { cwd, agent } = await ask(0);
  expect(cwd).toBe('/works/new');
  for (const part of ['docs/r.html', 'use the skill', 'bigger letters']) expect(agent?.firstPrompt).toContain(part);
});

it('asks for the link when there is none, and still shows what was made', async () => {
  linked = [];
  await show();
  expect(screen.getByText('links.start')).toBeInTheDocument();
  expect(invoke).not.toHaveBeenCalledWith('library_sites');
  expect(screen.getByText('Known')).toBeInTheDocument();
});

it('tells when the list can not be loaded', async () => {
  refuse = 'no network';
  await show();
  expect(screen.getByText(/library\.failed no network/)).toBeInTheDocument();
});
