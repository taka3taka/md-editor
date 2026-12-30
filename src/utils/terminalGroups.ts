import type { TerminalTab } from './terminalStore';

/** What the terminal list can be grouped by. */
export const GROUPINGS = ['none', 'cwd', 'addDirs', 'project'] as const;
export type TerminalGrouping = (typeof GROUPINGS)[number];

export interface TerminalGroup {
  /** Identifies the group across restarts, so it stays folded. */
  id: string;
  /** Empty for the terminals without a folder or project. */
  label: string;
  /** Full paths, one per line. */
  title: string;
  /** The group of the bots, which is the same whatever the list is grouped by. */
  bots: boolean;
  /** `index` is the position in the ungrouped list. */
  items: { tab: TerminalTab; index: number }[];
}

/** The minute something last happened in a terminal, in milliseconds. */
export const minuteOf = ({ updated = 0 }: TerminalTab) => Math.floor(updated / 60_000) * 60_000;

/** The ones used last come first; those of the same minute stay in the order they were opened. */
export const latestFirst = (tabs: TerminalTab[]) =>
  tabs.map((tab, index) => ({ tab, index })).sort((a, b) => minuteOf(b.tab) - minuteOf(a.tab));

/** Only the time for today, and the date as well for other days. */
export const formatUpdated = (time: number, now = new Date()) => {
  const at = new Date(time);
  const clock = `${at.getHours()}:${String(at.getMinutes()).padStart(2, '0')}`;
  if (at.toDateString() === now.toDateString()) return clock;
  const day = `${at.getMonth() + 1}/${at.getDate()}`;
  return at.getFullYear() === now.getFullYear() ? `${day} ${clock}` : `${at.getFullYear()}/${day}`;
};

const trimPath = (path: string) => path.trim().replace(/(?!^)[\\/]+$/, '');

export const folderName = (cwd?: string) => cwd?.split(/[\\/]/).filter(Boolean).pop();

/** The values a terminal is grouped by. The same added folders in another order are the same group. */
const groupValues = (tab: TerminalTab, by: TerminalGrouping): string[] => {
  if (by === 'cwd') return [trimPath(tab.cwd ?? '')].filter(Boolean);
  if (by === 'addDirs') return [...new Set((tab.agent?.addDirs ?? '').split('\n').map(trimPath).filter(Boolean))].sort();
  if (by === 'project') return [(tab.agent?.project ?? '').trim()].filter(Boolean);
  return [];
};

export const groupId = (tab: TerminalTab, by: TerminalGrouping) => (tab.agent?.bot ? 'bots' : `${by}:${groupValues(tab, by).join('\n')}`);

/** The groups in the order their first terminal was opened, each with the ones used last first; then those that belong nowhere, and the bots. */
export const groupTabs = (tabs: TerminalTab[], by: TerminalGrouping): TerminalGroup[] => {
  const groups = new Map<string, TerminalGroup>();
  tabs.forEach((tab, index) => {
    const id = groupId(tab, by);
    const bots = Boolean(tab.agent?.bot);
    const values = bots ? [] : groupValues(tab, by);
    const label = values.map((value) => (by === 'project' ? value : folderName(value) ?? value)).join(', ');
    const group = groups.get(id) ?? { id, label, title: values.join('\n'), bots, items: [] };
    group.items.push({ tab, index });
    groups.set(id, group);
  });
  const all = [...groups.values()];
  all.forEach((group) => group.items.sort((a, b) => minuteOf(b.tab) - minuteOf(a.tab)));
  const rank = ({ label, bots }: TerminalGroup) => (bots ? 2 : label ? 0 : 1);
  return all.sort((a, b) => rank(a) - rank(b));
};
