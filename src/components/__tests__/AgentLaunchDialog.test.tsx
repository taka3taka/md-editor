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
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('agent_sessions', { kind: 'codex', cwd: '/dev/a', open: [] }));
    fireEvent.mouseDown(screen.getByLabelText('claude.permissionMode'));
    fireEvent.click(screen.getByText('read-only'));
    fireEvent.click(screen.getByText('claude.launch'));
    expect(terminalStore.get().tabs[0]).toMatchObject({ cwd: '/dev/a', agent: { kind: 'codex', permissionMode: 'read-only' } });
  });
});
