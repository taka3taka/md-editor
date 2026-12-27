import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import AgentLaunchDialog from '../AgentLaunchDialog';
import { terminalStore } from '../../utils/terminalStore';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve([])) }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }) }));

beforeEach(() => {
  localStorage.clear();
  terminalStore.reset();
  vi.clearAllMocks();
});

const open = (kind: 'claude' | 'codex') => {
  render(<AgentLaunchDialog />);
  act(() => { terminalStore.askAgent(kind, '/dev/a'); });
};

describe('AgentLaunchDialog', () => {
  it('shows the settings the agent has', () => {
    open('claude');
    expect(screen.getByLabelText('claude.systemPrompt')).toBeInTheDocument();
    expect(screen.getByLabelText('claude.remoteControl')).toBeInTheDocument();
  });

  it('starts Codex with its own choices and conversations', async () => {
    open('codex');
    expect(screen.queryByLabelText('claude.systemPrompt')).toBeNull();
    expect(screen.queryByLabelText('claude.remoteControl')).toBeNull();
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('agent_sessions', { kind: 'codex', cwd: '/dev/a', open: [], search: null }));
    fireEvent.mouseDown(screen.getByLabelText('claude.permissionMode'));
    fireEvent.click(screen.getByText('read-only'));
    fireEvent.click(screen.getByText('claude.launch'));
    expect(terminalStore.get().tabs[0]).toMatchObject({ cwd: '/dev/a', agent: { kind: 'codex', permissionMode: 'read-only' } });
  });

  it('finds a conversation by what was said and resumes it', async () => {
    const session = { id: '01234567-89ab-cdef-0123-456789abcdef', title: 'Relay', modified: 0, excerpt: 'use Noise here' };
    open('claude');
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('agent_sessions', expect.objectContaining({ search: null })));
    vi.mocked(invoke).mockClear();
    vi.mocked(invoke).mockResolvedValue([session]);
    const field = screen.getByLabelText('claude.session');
    act(() => { field.focus(); });
    fireEvent.change(field, { target: { value: 'noi' } });
    fireEvent.change(field, { target: { value: 'noise ' } });
    fireEvent.click(await screen.findByText('use Noise here'));
    // Neither for every letter, nor for the title that is in the field now
    await new Promise((resolve) => setTimeout(resolve, 500));
    const searches = vi.mocked(invoke).mock.calls.map(([, args]) => (args as { search: string | null }).search).filter(Boolean);
    expect(searches).toEqual(['noise']);
    expect(field).toHaveValue('Relay');
    fireEvent.click(screen.getByText('claude.resume'));
    expect(terminalStore.get().tabs[0].agent?.sessionId).toBe(session.id);
  });
});
