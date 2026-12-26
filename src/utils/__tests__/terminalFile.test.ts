import { beforeEach, describe, expect, it } from 'vitest';
import { exportTerminals, importTerminals, isOpen, parseTerminals } from '../terminalFile';
import { agentOptionsOf, loadAgentOptions, loadProjects, saveAgentOptions, terminalStore } from '../terminalStore';

const ID = '11111111-2222-4333-8444-555555555555';
const options = (change = {}) => ({ ...agentOptionsOf({ key: 0 }), ...change });
const open = () => terminalStore.get().tabs;
const fileOf = (content: object) => parseTerminals(JSON.stringify({ type: 'md-editor-terminals', version: 1, ...content }));

describe('terminal file', () => {
  beforeEach(() => {
    localStorage.clear();
    terminalStore.reset();
  });

  it('brings the agent terminals, projects and defaults back on another computer', () => {
    saveAgentOptions('claude', options({ model: 'opus' }));
    terminalStore.openAgent('claude', '/dev/a', options({ project: 'one', addDirs: '/dev/b' }), ID);
    terminalStore.open('/dev/shell');
    const content = exportTerminals(open());
    localStorage.clear();
    terminalStore.reset();

    const file = parseTerminals(content);
    expect(file.terminals).toHaveLength(1);
    importTerminals(file, file.terminals);
    expect(open()).toHaveLength(1);
    expect(open()[0]).toMatchObject({ cwd: '/dev/a', agent: { kind: 'claude', sessionId: ID, project: 'one', addDirs: '/dev/b' } });
    expect(open()[0].agent?.uid).toBeTruthy();
    expect(loadProjects()).toEqual(['one']);
    expect(loadAgentOptions('claude').model).toBe('opus');
  });

  it('adds to what is there without opening a conversation twice or changing the defaults', () => {
    saveAgentOptions('claude', options({ model: 'sonnet' }));
    terminalStore.openAgent('claude', '/dev/a', options({ project: 'mine' }), ID);
    const file = fileOf({
      terminals: [{ kind: 'claude', cwd: '/dev/a', sessionId: ID }, { kind: 'codex', cwd: '/dev/a', sessionId: '' }],
      projects: ['theirs', 'mine'],
      defaults: { claude: { model: 'opus' } },
    });
    expect(file.terminals.map((terminal) => isOpen(terminal, open()))).toEqual([true, false]);
    importTerminals(file, file.terminals);
    expect(open().map((tab) => tab.agent?.kind)).toEqual(['claude', 'codex']);
    expect(loadProjects()).toEqual(['mine', 'theirs']);
    expect(loadAgentOptions('claude').model).toBe('sonnet');
  });

  it('takes only known settings of the right type and no mode that skips the checks', () => {
    const [terminal] = fileOf({
      terminals: [
        { kind: 'claude', cwd: 1, sessionId: '--help', options: { permissionMode: 'bypassPermissions', model: 5, name: 'a', other: 'x' } },
        { kind: 'unknown' },
        null,
      ],
    }).terminals;
    expect(terminal).toEqual({ kind: 'claude', cwd: '', sessionId: '', options: options({ name: 'a' }) });
  });

  it('takes no arguments, instructions, folders or permissions into the defaults, which are not shown', () => {
    const { defaults } = fileOf({
      defaults: { claude: { model: 'opus', extraArgs: '--dangerously-skip-permissions', systemPrompt: 'x', addDirs: '/', permissionMode: 'auto', remoteControl: true } },
    });
    expect(defaults).toEqual({ claude: options({ model: 'opus' }) });
  });

  it('takes no value that would pass for an argument', () => {
    const [terminal] = fileOf({
      terminals: [{ kind: 'claude', options: { name: '--dangerously-skip-permissions', model: ' -x', effort: '--y', addDirs: '/a\n--z\n/b' } }],
    }).terminals;
    expect(terminal.options).toEqual(options({ addDirs: '/a\n/b' }));
  });

  it('refuses other files', () => {
    expect(() => parseTerminals('{"theme":"dark"}')).toThrow();
    expect(() => parseTerminals('no json')).toThrow();
  });
});
