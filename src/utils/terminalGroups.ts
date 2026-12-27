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

/** The groups in the order their first terminal was opened; then those that belong nowhere, and the bots. */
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
  const rank = ({ label, bots }: TerminalGroup) => (bots ? 2 : label ? 0 : 1);
  return all.sort((a, b) => rank(a) - rank(b));
};
