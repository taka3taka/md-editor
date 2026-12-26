/** How often a terminal is checked for work going on. */
export const TICK_MS = 500;
/** Output this soon after a key or a resize is its echo rather than work. */
const ECHO_MS = 700;
/** Ticks looked back on. A single line of output is not work; a spinner redrawn in most of them is. */
const TICKS = 4;

/**
 * Tells from the output whether a program is working. While they work, the
 * agents keep redrawing their screen; waiting for the user they are silent.
 */
export class ActivityMeter {
  private recent: boolean[] = [];
  private output = false;
  private lastInput = -Infinity;
  private busy = false;

  onOutput() {
    this.output = true;
  }

  onInput(now: number) {
    this.lastInput = now;
  }

  tick(now: number): boolean {
    const { output } = this;
    this.output = false;
    // Nothing can be told while the user types, so leave it as it was
    if (now - this.lastInput < ECHO_MS) return this.busy;
    this.recent = [...this.recent, output].slice(-TICKS);
    const active = this.recent.filter(Boolean).length;
    this.busy = this.busy ? active > 0 : active >= TICKS - 1;
    return this.busy;
  }
}

/** What Claude Code tells with the first character of the title: a star while it waits, a turning circle while it works. */
export const busyFromTitle = (title: string): boolean | undefined => {
  if (/^✳/u.test(title)) return false;
  if (/^[◐◓◑◒\u2800-\u28ff]/u.test(title)) return true;
  return undefined;
};

/** The start of the id of a conversation, which Codex is told to put first in its title. */
const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]+/;

export const sessionFromTitle = (title: string) => ID.exec(title)?.[0];

/** The name of the conversation in the title of an agent, empty as long as it has none. */
export const nameFromTitle = (title: string) => {
  const text = title
    .replace(/^[✳◐◓◑◒\u2800-\u28ff]\s*/u, '')
    .replace(/^[0-9a-f]{8}-[0-9a-f-]+(\.\.\.)?( \| |$)/, '')
    .trim();
  return text === 'Claude Code' || ID.test(text) ? '' : text;
};
