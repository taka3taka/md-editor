import { describe, it, expect, beforeEach } from 'vitest';
import { GROUPINGS, groupTabs } from '../terminalGroups';
import { claudeOptionsOf, deleteProject, initialState, loadClaudeOptions, loadProjects, splitLayout, terminalStore } from '../terminalStore';

describe('terminalStore', () => {
  beforeEach(() => {
    localStorage.clear();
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

  it('groups the terminals by folder, added folders or project', () => {
    const options = loadClaudeOptions();
    terminalStore.open('/dev/a/');
    terminalStore.openClaude('/dev/a', { ...options, addDirs: '/x/one\n/x/two', project: 'Shop' });
    terminalStore.openClaude('/dev/b', { ...options, addDirs: ' /x/two/\n\n/x/one', project: 'Shop' });
    const shape = (by: Parameters<typeof groupTabs>[1]) =>
      groupTabs(terminalStore.get().tabs, by).map((group) => [group.label, group.items.map((item) => item.index)]);
    expect(shape('cwd')).toEqual([['a', [0, 1]], ['b', [2]]]);
    expect(shape('addDirs')).toEqual([['one, two', [1, 2]], ['', [0]]]);
    expect(shape('project')).toEqual([['Shop', [1, 2]], ['', [0]]]);
  });

  it('groups by the start folder until another grouping is chosen', () => {
    expect(initialState().groupBy).toBe('cwd');
    for (const by of GROUPINGS) {
      terminalStore.setGroupBy(by);
      expect(initialState().groupBy).toBe(by);
    }
  });

  it('remembers the grouping and folds, and unfolds the group of a new terminal', () => {
    terminalStore.open('/dev/a');
    terminalStore.setGroupBy('cwd');
    terminalStore.toggleGroup('cwd:/dev/a');
    expect(initialState()).toMatchObject({ groupBy: 'cwd', folded: ['cwd:/dev/a'] });
    terminalStore.open('/dev/b');
    expect(terminalStore.get().folded).toEqual(['cwd:/dev/a']);
    terminalStore.open('/dev/a');
    expect(terminalStore.get().folded).toEqual([]);
  });

  it('starts in the saved conversation that was chosen', () => {
    terminalStore.openClaude('/dev/a', loadClaudeOptions(), 'saved');
    terminalStore.openClaude('/dev/a', loadClaudeOptions());
    const [resumed, fresh] = terminalStore.get().tabs;
    expect(resumed.claude?.sessionId).toBe('saved');
    expect(fresh.claude?.sessionId).toMatch(/^[0-9a-f-]{36}$/);
  });

  it('changes the name and project of a running terminal, and restarts it for the rest', () => {
    terminalStore.openClaude('/dev/a', { ...loadClaudeOptions(), model: 'opus' });
    terminalStore.open('/dev/b');
    terminalStore.setGroupBy('project');
    terminalStore.toggleGroup('project:Shop');
    const before = terminalStore.get().tabs[0];
    terminalStore.editClaude(before.key);
    expect(terminalStore.get().claudeDialog?.tab).toBe(before);

    const options = { ...claudeOptionsOf(before), name: 'Front', project: 'Shop' };
    terminalStore.updateClaude(before.key, options);
    const renamed = terminalStore.get().tabs[0];
    expect(renamed.key).toBe(before.key);
    expect(terminalStore.get()).toMatchObject({ claudeDialog: null, folded: [] });
    expect(loadProjects()).toEqual(['Shop']);

    terminalStore.select(before.key);
    terminalStore.updateClaude(before.key, { ...options, model: 'sonnet' });
    const [restarted, shell] = terminalStore.get().tabs;
    expect(restarted.key).not.toBe(before.key);
    expect(terminalStore.get().activeKey).toBe(restarted.key);
    expect(shell.cwd).toBe('/dev/b');
    // The same conversation
    expect(restarted.claude).toEqual({ ...before.claude, ...options, model: 'sonnet' });
    expect(initialState().tabs[0].claude).toEqual(restarted.claude);
  });

  it('keeps the projects after their terminals are closed, until removed', () => {
    const options = loadClaudeOptions();
    for (const project of ['A', 'B', '', 'A']) terminalStore.openClaude('/dev', { ...options, project });
    terminalStore.reset();
    expect(loadProjects()).toEqual(['A', 'B']);
    deleteProject('A');
    expect(loadProjects()).toEqual(['B']);
  });

  it('keeps the file view hidden over a restart when a terminal comes back', () => {
    terminalStore.openClaude('C:\\work', loadClaudeOptions());
    terminalStore.setViewerHidden(true);
    expect(initialState().viewerHidden).toBe(true);
    terminalStore.setViewerHidden(false);
    expect(initialState().viewerHidden).toBe(false);
  });
});
