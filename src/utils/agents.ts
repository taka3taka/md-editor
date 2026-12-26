/** The AI agents that can run in a terminal, and what sets them apart. */
export const AGENT_KINDS = ['claude', 'codex', 'gemini'] as const;
export type AgentKind = (typeof AGENT_KINDS)[number];

export interface Agent {
  name: string;
  /** Tells the agents apart (with a neutral icon, not their trademarked logos). */
  color: string;
  /** Suggestions; any other model can be typed in. */
  models: readonly string[];
  efforts: readonly string[];
  // Bypassing all permission checks is deliberately not offered.
  permissionModes: readonly string[];
  /** What the agent takes as a line break, sent for Shift+Enter. */
  lineBreak: string;
  /** Has settings that only Claude Code knows: a system prompt, CLAUDE.md files, a phone app. */
  extras: boolean;
  argsExample: string;
}

export const AGENTS: Record<AgentKind, Agent> = {
  claude: {
    name: 'Claude Code',
    color: '#d97757',
    models: ['opus', 'sonnet', 'haiku', 'fable'],
    efforts: ['low', 'medium', 'high', 'xhigh', 'max'],
    permissionModes: ['manual', 'acceptEdits', 'auto', 'plan', 'dontAsk'],
    lineBreak: '\x1b\r',
    extras: true,
    argsExample: '--chrome',
  },
  codex: {
    name: 'Codex',
    color: '#4fb3a1',
    models: ['gpt-6.3-astra', 'gpt-6.2-sol', 'gpt-6.1-terra', 'gpt-6-luna'],
    efforts: ['low', 'medium', 'high', 'xhigh', 'max'],
    permissionModes: ['read-only', 'workspace-write', 'approve-for-me'],
    lineBreak: '\n',
    extras: false,
    argsExample: '--search',
  },
  gemini: {
    name: 'Gemini',
    color: '#7c9cf5',
    models: ['gemini-4-neon-high', 'gemini-4-carbon-high', 'gemini-4-hydrogen-high', 'gemini-helium-high'],
    efforts: ['low', 'medium', 'high', 'xhigh', 'max'],
    permissionModes: ['accept-edits', 'auto', 'plan'],
    lineBreak: '\n',
    extras: false,
    argsExample: '--sandbox',
  },
};
