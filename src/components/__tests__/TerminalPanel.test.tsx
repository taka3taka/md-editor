import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import TerminalPanel from '../TerminalPanel';
import { terminalStore } from '../../utils/terminalStore';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve('bash')) }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
vi.mock('../TerminalView', () => ({ default: () => null }));
vi.mock('../AgentLaunchDialog', () => ({ default: () => null }));

const KEY = 'mdviewer.terminalListWidth';

const drag = async (to: number) => {
  await act(async () => { render(<TerminalPanel />); });
  const list = screen.getByRole('tablist').parentElement!;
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
  expect(screen.getAllByRole('tab').map((tab) => tab.textContent)).toEqual(['2: b']);
  expect(screen.getAllByTestId('terminal-cell')).toHaveLength(2);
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
    expect(list).toHaveStyle({ width: '200px' });
    expect(localStorage.getItem(KEY)).toBe('200');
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
    fireEvent.click(screen.getByLabelText('terminal.showViewer'));
    expect(headerSlot).toBeEmptyDOMElement();
    headerSlot.remove();
  });
});
