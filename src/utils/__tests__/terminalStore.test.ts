import { describe, it, expect, beforeEach } from 'vitest';
import { initialState, loadClaudeOptions, splitLayout, terminalStore } from '../terminalStore';

describe('terminalStore', () => {
  beforeEach(() => {
    terminalStore.reset();
    terminalStore.setDefaultCwd('C:\\work');
  });

  it('starts a shell on first toggle and keeps it when hidden', () => {
    terminalStore.toggle();
    expect(terminalStore.get().tabs).toHaveLength(1);
    expect(terminalStore.get().tabs[0].cwd).toBe('C:\\work');
    terminalStore.toggle();
    expect(terminalStore.get().visible).toBe(false);
    terminalStore.toggle();
    expect(terminalStore.get().tabs).toHaveLength(1);
  });

  it('keeps the terminals when moved and remembers the position', () => {
    terminalStore.open('a');
    terminalStore.setPosition('right');
    expect(terminalStore.get()).toMatchObject({ position: 'right', visible: true });
    expect(terminalStore.get().tabs).toHaveLength(1);
    expect(localStorage.getItem('mdviewer.terminalPosition')).toBe('right');
  });

  it('starts the missing shells when split and lays them out for the position', () => {
    terminalStore.open('a');
    const first = terminalStore.get().activeKey;
    terminalStore.setSplit(6);
    expect(terminalStore.get().tabs).toHaveLength(6);
    expect(terminalStore.get().activeKey).toBe(first);
    expect(splitLayout(terminalStore.get())).toMatchObject({ columns: 3, rows: 2 });
    terminalStore.setPosition('right');
    expect(splitLayout(terminalStore.get())).toMatchObject({ columns: 2, rows: 3 });
  });

  it('shows the group holding the active terminal', () => {
    terminalStore.setSplit(2);
    terminalStore.open('c');
    const { tabs } = terminalStore.get();
    expect(splitLayout(terminalStore.get()).keys).toEqual([tabs[2].key]);
    terminalStore.select(tabs[1].key);
    expect(splitLayout(terminalStore.get()).keys).toEqual([tabs[0].key, tabs[1].key]);
  });

  it('brings back the Claude Code terminals, but not the shells', () => {
    const options = { ...loadClaudeOptions(), model: 'opus' };
    terminalStore.open('shell');
    terminalStore.openClaude('a', options);
    terminalStore.openClaude('b', options);
    const restored = initialState();
    expect(restored.visible).toBe(true);
    expect(restored.tabs.map((tab) => tab.cwd)).toEqual(['a', 'b']);
    expect(restored.tabs[0].claude).toEqual(terminalStore.get().tabs[1].claude);
    terminalStore.close(terminalStore.get().tabs[1].key);
    expect(initialState().tabs.map((tab) => tab.cwd)).toEqual(['b']);
  });

  it('selects a neighbour when the active terminal closes and hides after the last', () => {
    terminalStore.open('a');
    terminalStore.open('b');
    const [first, second] = terminalStore.get().tabs;
    terminalStore.close(second.key);
    expect(terminalStore.get().activeKey).toBe(first.key);
    terminalStore.close(first.key);
    expect(terminalStore.get()).toMatchObject({ visible: false, activeKey: null });
  });

  it('puts the file view away only while the terminal is shown', () => {
    terminalStore.open('C:\\work');
    terminalStore.setViewerHidden(true);
    expect(terminalStore.get().viewerHidden).toBe(true);
    terminalStore.hide();
    expect(terminalStore.get().viewerHidden).toBe(false);

    terminalStore.toggle();
    terminalStore.setViewerHidden(true);
    terminalStore.close(terminalStore.get().tabs[0].key);
    expect(terminalStore.get().viewerHidden).toBe(false);
  });

  it('keeps the file view hidden over a restart when a terminal comes back', () => {
    terminalStore.openClaude('C:\\work', loadClaudeOptions());
    terminalStore.setViewerHidden(true);
    expect(initialState().viewerHidden).toBe(true);
    terminalStore.setViewerHidden(false);
    expect(initialState().viewerHidden).toBe(false);
  });
});
