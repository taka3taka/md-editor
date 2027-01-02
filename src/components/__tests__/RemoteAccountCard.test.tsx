import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string, values?: { name?: string }) => (values?.name ? `${key}:${values.name}` : key), i18n: { language: 'en' } }) }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import RemoteAccountCard from '../settings/RemoteAccountCard';

const T = (key: string) => `settings.remote.account.${key}`;
const me = { name: 'Ann', devices: [{ key: 'k', kind: 'mde', name: 'Mac mini', added: 0, seen: null }, { key: 'p', kind: 'mdr', name: 'iPhone', added: 0, seen: 5 }] };
let account: unknown;
beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  invoke.mockReset().mockImplementation((command: string) => Promise.resolve(command === 'remote_account' ? account : command === 'remote_login' ? 'ABCD-2345' : undefined));
});
afterEach(() => vi.useRealTimers());

describe('RemoteAccountCard', () => {
  it('is not there when the relay has no accounts', async () => {
    account = null;
    const { container } = render(<RemoteAccountCard />);
    await act(async () => {});
    expect(container).toBeEmptyDOMElement();
  });

  it('shows the code until the browser is done, and then the devices', async () => {
    account = { origin: 'https://a.example', key: 'k', me: null };
    render(<RemoteAccountCard />);
    fireEvent.click(await screen.findByText(T('login')));
    expect(await screen.findByText('ABCD-2345')).toBeInTheDocument();
    account = { origin: 'https://a.example', key: 'k', me };
    await act(async () => { await vi.advanceTimersByTimeAsync(3100); });
    expect(screen.getByText(`${T('as')}:Ann`)).toBeInTheDocument();
    expect(screen.queryByText('ABCD-2345')).toBeNull();
    expect(screen.getByText(`Mac mini (${T('this')})`)).toBeInTheDocument();
  });

  it('logs out only after asking', async () => {
    account = { origin: 'https://a.example', key: 'k', me };
    render(<RemoteAccountCard />);
    fireEvent.click(await screen.findByText(T('logout')));
    expect(invoke).not.toHaveBeenCalledWith('remote_logout');
    expect(screen.getByText(T('leaveNote'))).toBeInTheDocument();
    await act(async () => { fireEvent.click(screen.getByText(T('logout'))); });
    expect(invoke).toHaveBeenCalledWith('remote_logout');
  });
});
