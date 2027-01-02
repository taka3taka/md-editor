import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import LinkCard from '../settings/LinkCard';

const changed = vi.hoisted(() => ({ tell: () => {} }));
const i18n = vi.hoisted(() => ({ t: (key: string) => key, i18n: { language: 'en' } }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async (_: string, handler: () => void) => { changed.tell = handler; return () => {}; }) }));
vi.mock('../../utils/platform', () => ({ getPlatform: () => 'mac' }));
vi.mock('react-i18next', () => ({ useTranslation: () => i18n }));

let user: string;
let status: string;
let told: boolean;
beforeEach(() => {
  vi.useFakeTimers();
  user = '';
  status = 'pending';
  told = true;
  vi.mocked(invoke).mockReset().mockImplementation(async (command) => {
    if (command === 'links') return [{ kind: 'sites', base: 'https://s.example', user }];
    if (command === 'link_start') return 'BCDF-GHJK';
    if (command === 'link_poll') { if (status === 'ok') { user = 'Taka'; changed.tell(); } return status; }
    if (command === 'link_remove') { user = ''; changed.tell(); return told; }
    return undefined;
  });
});
afterEach(() => vi.useRealTimers());
const show = async () => { await act(async () => { render(<LinkCard kind="sites" />); }); };
const press = async (name: string) => { await act(async () => { fireEvent.click(screen.getByText(name)); }); };
const wait = async (ms: number) => { await act(async () => { await vi.advanceTimersByTimeAsync(ms); }); };

it('shows the code until it is allowed in the browser, and can be removed', async () => {
  await show();
  await press('links.start');
  expect(invoke).toHaveBeenCalledWith('link_start', { kind: 'sites', base: 'https://s.example' });
  expect(screen.getByText('BCDF-GHJK')).toBeInTheDocument();
  await wait(3000);
  expect(screen.getByText('BCDF-GHJK')).toBeInTheDocument();
  status = 'ok';
  await wait(3000);
  expect(screen.queryByText('BCDF-GHJK')).toBeNull();
  expect(screen.getByText('links.linked')).toBeInTheDocument();
  // Only after it is pressed twice
  await press('links.remove');
  expect(invoke).not.toHaveBeenCalledWith('link_remove', expect.anything());
  told = false;
  await press('links.removeNow');
  expect(screen.getByText('links.notLinked')).toBeInTheDocument();
  expect(screen.getByText('links.notTold')).toBeInTheDocument();
});

it('tells when it was declined, and stops asking', async () => {
  await show();
  await press('links.start');
  status = 'denied';
  await wait(3000);
  expect(screen.getByText('links.denied')).toBeInTheDocument();
  vi.mocked(invoke).mockClear();
  await wait(9000);
  expect(invoke).not.toHaveBeenCalledWith('link_poll', expect.anything());
});
