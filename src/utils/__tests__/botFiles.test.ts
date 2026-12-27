import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Tab } from '../../types/tab';
import { contentAfterBot, isBotFile, knowBotFile, mergeMemory, withoutRemote } from '../botFiles';

let file = '';
vi.mock('../../api/desktopApi', () => ({
  desktopApi: { readFileByPath: async () => ({ content: file }), getFileHash: async () => ({ hash: file, modified_time: 0, file_size: 0 }) },
}));

const START = '# Memory\n\n- b\n- a\n';
const tab = (content: string, isModified: boolean, name = 'MEMORY.md') => ({ id: 't', content, isModified, filePath: `/h/.md-e/bots/mina/${name}` }) as Tab;

describe('files of a bot', () => {
  beforeEach(() => { file = START; });

  it('knows them by their place', () => {
    expect(isBotFile('/h/.md-e/bots/mina/SOUL.md')).toBe(true);
    expect(isBotFile('/h/notes/MEMORY.md')).toBe(false);
    expect(isBotFile(undefined)).toBe(false);
  });

  it('merges what both changed line by line', () => {
    expect(mergeMemory(START, '# Memory\n\n- b\n- mine\n', '# Memory\n\n- theirs\n- a\n')).toBe('# Memory\n\n- theirs\n- mine\n');
    expect(mergeMemory(START, START, START)).toBe(START);
    expect(mergeMemory('', '', '- x\n')).toContain('- x');
  });

  it('does not bring back what the user removes after a merge', async () => {
    knowBotFile(tab(START, false));
    file = '# Memory\n\n- c\n- b\n- a\n';
    const first = await contentAfterBot(tab(START + '- mine\n', true));
    expect(first?.content).toBe('# Memory\n\n- c\n- b\n- a\n- mine\n');
    first?.take();
    file = '# Memory\n\n- d\n- c\n- b\n- a\n';
    const second = await contentAfterBot(tab('# Memory\n\n- b\n- a\n- mine\n', true));
    expect(second?.content).toBe('# Memory\n\n- d\n- b\n- a\n- mine\n');
  });

  it('asks when an edit is older than what is known', async () => {
    expect(await contentAfterBot({ ...tab('- old', true), id: 'restored' })).toBeUndefined();
  });

  it('loads nothing from the internet', () => {
    const html = withoutRemote('<p style="background:url(https://a/1)">x<img src="https://a/2" alt="cat"><img src=" //a/3"><img srcset="https://a/4 1x"><svg><image href="http://a/5"></image><rect fill="url(https://a/6)" mask="URL (//a/7)"></rect></svg>'
      + '<b style="background:\\75rl(//a/6)">y</b><table background="https://a/7"></table><i style="color: red">z</i><img src="cat.png"><a href="https://a/link">l</a><img src="ht\ntps://a/1"><img src="/\t/a/2"><img src="\\\\a/3"><img src="https:a/4"><img src="data:image/png;base64,AA"></p>');
    expect(html).not.toMatch(/a\/[1-7]/);
    expect(html).toContain('cat.png');
    expect(html).toContain('data:image');
    expect(html.match(/src=/g)).toHaveLength(2);
    expect(html).toContain('color: red');
    expect(html).toContain('https://a/link');
  });

  it('takes over what was not edited, and asks about other edited files', async () => {
    expect((await contentAfterBot(tab('old', false, 'SOUL.md')))?.content).toBe(START);
    expect(await contentAfterBot(tab('old', true, 'SOUL.md'))).toBeUndefined();
  });
});
