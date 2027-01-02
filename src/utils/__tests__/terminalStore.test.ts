import { describe, it, expect, beforeEach } from 'vitest';
import { GROUPINGS, groupTabs } from '../terminalGroups';
import { agentOptionsOf, deleteProject, initialState, loadAgentOptions, loadProjects, saveAgentOptions, splitLayout, terminalStore } from '../terminalStore';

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
    expect(terminalStore.get()).toMatchObject({ visible: true, screenHidden: true });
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
    const options = { ...loadAgentOptions(), model: 'opus' };
    terminalStore.open('shell');
    terminalStore.openAgent('claude', 'a', options);
    terminalStore.openAgent('claude', 'b', options);
    const restored = initialState();
    expect(restored.visible).toBe(true);
    expect(restored.tabs.map((tab) => tab.cwd)).toEqual(['a', 'b']);
    expect(restored.tabs[0].agent).toEqual(terminalStore.get().tabs[1].agent);
    terminalStore.close(terminalStore.get().tabs[1].key);
    expect(initialState().tabs.map((tab) => tab.cwd)).toEqual(['b']);
  });

  it('shows the same agent terminal and split after a restart', () => {
    const shown = () => {
      const { tabs, activeKey, split } = initialState();
      return [tabs.find((tab) => tab.key === activeKey)?.cwd, split];
    };
    for (const cwd of ['a', 'b', 'c']) terminalStore.openAgent('claude', cwd, loadAgentOptions());
    const [first, second] = terminalStore.get().tabs;
    expect(shown()).toEqual(['c', 1]);
    terminalStore.select(second.key);
    terminalStore.setSplit(2);
    expect(shown()).toEqual(['b', 2]);
    // A shell does not come back, so the agent shown before it does
    terminalStore.open('shell');
    expect(shown()).toEqual(['b', 2]);
    terminalStore.close(second.key);
    expect(shown()).toEqual(['a', 2]);
    terminalStore.select(first.key);
    localStorage.setItem('mdviewer.terminalSplit', '3');
    expect(shown()).toEqual(['a', 1]);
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
    terminalStore.toggle();
    // The list stays
    expect(terminalStore.get()).toMatchObject({ visible: true, screenHidden: true });
    expect(terminalStore.get().viewerHidden).toBe(false);

    terminalStore.toggle();
    terminalStore.setViewerHidden(true);
    terminalStore.close(terminalStore.get().tabs[0].key);
    expect(terminalStore.get().viewerHidden).toBe(false);
  });

  it('groups the terminals by folder, added folders or project', () => {
    const options = loadAgentOptions();
    terminalStore.open('/dev/a/');
    terminalStore.openAgent('claude', '/dev/a', { ...options, addDirs: '/x/one\n/x/two', project: 'Shop' });
    terminalStore.openAgent('claude', '/dev/b', { ...options, addDirs: ' /x/two/\n\n/x/one', project: 'Shop' });
    const shape = (by: Parameters<typeof groupTabs>[1]) =>
      groupTabs(terminalStore.get().tabs, by).map((group) => [group.label, group.items.map((item) => item.index)]);
    expect(shape('cwd')).toEqual([['a', [0, 1]], ['b', [2]]]);
    expect(shape('addDirs')).toEqual([['one, two', [1, 2]], ['', [0]]]);
    expect(shape('project')).toEqual([['Shop', [1, 2]], ['', [0]]]);
  });

  it('keeps the bots in a group of their own, after the others', () => {
    terminalStore.openBot({ id: 'mina', name: 'Mina', agent: 'claude', dir: '/bots/mina', chatSessionId: 'a' });
    terminalStore.openBot({ id: 'nina', name: 'Nina', agent: 'claude', dir: '/bots/nina', chatSessionId: 'b' });
    terminalStore.open('/dev/a');
    for (const by of ['cwd', 'addDirs', 'project'] as const) {
      const groups = groupTabs(terminalStore.get().tabs, by);
      expect(groups.map(({ bots, items }) => [bots, items.map(({ index }) => index)])).toEqual([[false, [2]], [true, [0, 1]]]);
    }
  });

  it('groups by the start folder until another grouping is chosen', () => {
    expect(initialState().groupBy).toBe('cwd');
    for (const by of GROUPINGS) {
      terminalStore.setGroupBy(by);
      expect(initialState().groupBy).toBe(by);
    }
  });

  it('groups by the day of the last use, the latest first and older ones together', () => {
    const now = new Date(2020, 4, 20, 0, 5);
    const used = (days: number, hour = 12) => new Date(2020, 4, 20 - days, hour).getTime();
    const ages = [30, 0, 6, 1, 7, 13, 14, 29, 2, 6];
    const tabs = [...ages.map((days, key) => ({ key, updated: days ? used(days) : now.getTime() })), { key: 10 }, { key: 11, updated: used(1, 23) }];
    expect(groupTabs(tabs, 'date', now).map(({ label, items }) => [label, items.map(({ index }) => index)])).toEqual([
      ['today', [1]], ['yesterday', [11, 3]], ['2020-05-18', [8]], ['2020-05-14', [2, 9]], ['week', [4, 5]], ['weeks', [6, 7]], ['month', [0]], ['', [10]],
    ]);
  });

  it('opens the folded group of today for a new terminal', () => {
    terminalStore.setGroupBy('date');
    terminalStore.foldGroups(['date:today', 'date:week'], true);
    terminalStore.open('/dev/a');
    expect(terminalStore.get().folded).toEqual(['date:week']);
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
    terminalStore.openAgent('claude', '/dev/a', loadAgentOptions(), 'saved');
    terminalStore.openAgent('claude', '/dev/a', loadAgentOptions());
    const [resumed, fresh] = terminalStore.get().tabs;
    expect(resumed.agent?.sessionId).toBe('saved');
    expect(fresh.agent?.sessionId).toMatch(/^[0-9a-f-]{36}$/);
  });

  it('changes the name and project of a running terminal, and restarts it for the rest', () => {
    terminalStore.openAgent('claude', '/dev/a', { ...loadAgentOptions(), model: 'opus' });
    terminalStore.open('/dev/b');
    terminalStore.setGroupBy('project');
    terminalStore.toggleGroup('project:Shop');
    const before = terminalStore.get().tabs[0];
    terminalStore.editAgent(before.key);
    expect(terminalStore.get().agentDialog?.tab).toBe(before);

    const options = { ...agentOptionsOf(before), name: 'Front', project: 'Shop' };
    terminalStore.updateAgent(before.key, options);
    const renamed = terminalStore.get().tabs[0];
    expect(renamed.key).toBe(before.key);
    expect(terminalStore.get()).toMatchObject({ agentDialog: null, folded: [] });
    expect(loadProjects()).toEqual(['Shop']);

    terminalStore.select(before.key);
    terminalStore.updateAgent(before.key, { ...options, model: 'sonnet' });
    const [restarted, shell] = terminalStore.get().tabs;
    expect(restarted.key).not.toBe(before.key);
    expect(terminalStore.get().activeKey).toBe(restarted.key);
    expect(shell.cwd).toBe('/dev/b');
    // The same conversation
    expect(restarted.agent).toEqual({ ...before.agent, ...options, model: 'sonnet' });
    expect(initialState().tabs[0].agent).toEqual(restarted.agent);
  });

  it('keeps the projects after their terminals are closed, until removed', () => {
    const options = loadAgentOptions();
    for (const project of ['A', 'B', '', 'A']) terminalStore.openAgent('claude', '/dev', { ...options, project });
    terminalStore.reset();
    expect(loadProjects()).toEqual(['A', 'B']);
    deleteProject('A');
    expect(loadProjects()).toEqual(['B']);
  });

  it('keeps the file view hidden over a restart when a terminal comes back', () => {
    terminalStore.openAgent('claude', 'C:\\work', loadAgentOptions());
    terminalStore.setViewerHidden(true);
    expect(initialState().viewerHidden).toBe(true);
    terminalStore.setViewerHidden(false);
    expect(initialState().viewerHidden).toBe(false);
  });

  it('keeps the settings and conversations of each agent apart', () => {
    terminalStore.reset();
    terminalStore.askAgent('codex', '/dev/a');
    expect(terminalStore.get().agentDialog).toEqual({ kind: 'codex', cwd: '/dev/a' });
    saveAgentOptions('codex', { ...loadAgentOptions('codex'), model: 'gpt-6-luna' });
    expect(loadAgentOptions('codex').model).toBe('gpt-6-luna');
    expect(loadAgentOptions('gemini').model).toBe('');

    terminalStore.openAgent('codex', '/dev/a', loadAgentOptions('codex'));
    const { key, agent } = terminalStore.get().tabs[0];
    // Codex tells its id only after it has started
    expect(agent).toMatchObject({ kind: 'codex', sessionId: '' });
    terminalStore.setSession(key, '01a2b42e-c301-7e71-924c-009dd');
    expect(terminalStore.get().tabs[0].key).toBe(key);
    expect(initialState().tabs[0].agent).toMatchObject({ kind: 'codex', sessionId: '01a2b42e-c301-7e71-924c-009dd' });
  });

  it('brings back the terminals saved before there were other agents', () => {
    localStorage.setItem('mdviewer.claudeTerminals', JSON.stringify([{ cwd: '/dev/a', claude: { uid: 'u', sessionId: 's', model: 'opus' } }]));
    expect(initialState().tabs).toMatchObject([{ cwd: '/dev/a', agent: { kind: 'claude', uid: 'u', sessionId: 's', model: 'opus' } }]);
  });
});
