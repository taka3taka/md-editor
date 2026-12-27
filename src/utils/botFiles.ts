import { desktopApi } from '../api/desktopApi';
import type { Tab } from '../types/tab';

const IN_BOT = /\/\.md-e\/bots\/[^/]+\//;
/** Files a bot writes too, so that they change while they are open. */
export const isBotFile = (path?: string): boolean => Boolean(path && IN_BOT.test(path));
const isMemory = (path?: string) => isBotFile(path) && path!.endsWith('/MEMORY.md');

/** Whether a browser would ask another server for this address. */
const leadsAway = (address: string): boolean => {
  // It leaves these out before it reads the address
  const plain = [...address].filter((c) => c > ' ').join('');
  if (/^https?:/i.test(plain)) return true;
  try {
    const { protocol, host } = new URL(plain, 'https://here.invalid/');
    return !['data:', 'blob:'].includes(protocol) && host !== 'here.invalid';
  } catch {
    return true;
  }
};

/**
 * Takes away what would load something from the internet when it is shown. Words from a mail could
 * make a bot write an address that tells its server what the bot has read.
 */
export const withoutRemote = (html: string): string => {
  const { body } = new DOMParser().parseFromString(html, 'text/html');
  for (const element of body.querySelectorAll('*')) {
    for (const { name, value } of [...element.attributes]) {
      const link = name === 'href' && element.tagName === 'A';
      const styled = name === 'style' ? /url|image|\\/i.test(value) : /url\s*\(|image-set|\\/i.test(value) && !['alt', 'title'].includes(name);
      const loads = styled || name === 'srcset' || (/src|href|poster|background|data$|action/.test(name) && leadsAway(value));
      if (!link && loads) element.removeAttribute(name);
    }
  }
  return body.innerHTML;
};

/** The memory as the file had it when a tab last took it over, by tab. */
const known = new Map<string, string>();
export const knowBotFile = (tab: Tab) => {
  if (!tab.isModified && isMemory(tab.filePath)) known.set(tab.id, tab.content);
};

const missing = (from: string, lines: string[]) => {
  const left = from.split('\n');
  return lines.filter((line) => {
    const at = left.indexOf(line);
    if (at >= 0) left.splice(at, 1);
    return at < 0;
  });
};

/** The memory with what both the user and the bot changed since `base`. Each line stands for itself. */
export const mergeMemory = (base: string, mine: string, theirs: string): string => {
  const added = missing(base, theirs.split('\n')).filter((line) => line.trim());
  const gone = missing(theirs, base.split('\n')).filter((line) => line.trim());
  const lines = mine.split('\n').filter((line) => {
    const at = gone.indexOf(line);
    if (at >= 0) gone.splice(at, 1);
    return at < 0;
  });
  const first = lines.findIndex((line) => line.startsWith('- '));
  lines.splice(first < 0 ? lines.length : first, 0, ...missing(mine, added));
  return lines.join('\n');
};

interface AfterBot {
  content: string;
  hash: Awaited<ReturnType<typeof desktopApi.getFileHash>>;
  /** To be called when the tab holds `content`. */
  take: () => void;
}

/**
 * What an open file of a bot should hold after the bot changed it. Nothing when the user has to
 * decide, because both changed a text that is more than a list of lines.
 */
export const contentAfterBot = async (tab: Tab): Promise<AfterBot | undefined> => {
  if (!isBotFile(tab.filePath)) return undefined;
  if (tab.isModified && !isMemory(tab.filePath)) return undefined;
  // First, so that what changes while the file is read is seen the next time
  const hash = await desktopApi.getFileHash(tab.filePath!);
  const { content: file, error } = await desktopApi.readFileByPath(tab.filePath!);
  if (error) return undefined;
  const base = known.get(tab.id);
  // Edited before the app was closed, so nobody knows what the bot added since
  if (tab.isModified && base === undefined) return undefined;
  const content = tab.isModified ? mergeMemory(base!, tab.content, file) : file;
  return { content, hash, take: () => { if (isMemory(tab.filePath)) known.set(tab.id, file); } };
};
