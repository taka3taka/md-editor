import { describe, expect, it } from 'vitest';
import { ActivityMeter, TICK_MS, busyFromTitle, nameFromTitle, sessionFromTitle } from '../terminalActivity';

/** Whether it counts as busy after each tick; a tick with `true` had output. */
const run = (meter: ActivityMeter, outputs: boolean[], from = 0) =>
  outputs.map((output, i) => {
    if (output) meter.onOutput();
    return meter.tick((from + i) * TICK_MS);
  });

describe('ActivityMeter', () => {
  it('counts output that goes on as work, but not a single line', () => {
    expect(run(new ActivityMeter(), [true, false, false, false])).toEqual([false, false, false, false]);
    expect(run(new ActivityMeter(), [true, true, true])).toEqual([false, false, true]);
  });

  it('bridges a short gap and ends after two seconds of silence', () => {
    expect(run(new ActivityMeter(), [true, true, true, false, true, false, false, false, false]).slice(2))
      .toEqual([true, true, true, true, true, true, false]);
  });

  it('does not take the echo of the keys for work', () => {
    const meter = new ActivityMeter();
    for (let i = 0; i < 8; i++) {
      meter.onInput(i * TICK_MS);
      meter.onOutput();
      expect(meter.tick(i * TICK_MS + 100)).toBe(false);
    }
  });
});

describe('titles of the agents', () => {
  const id = '01a2b459-a19e-79f1-849b-f14e53192e3d';

  it('tell whether Claude Code works', () => {
    expect(busyFromTitle('◐ Count')).toBe(true);
    expect(busyFromTitle('✳ Count')).toBe(false);
    expect(busyFromTitle('zsh')).toBeUndefined();
  });

  it('tell the name of the conversation, if it has one', () => {
    expect(nameFromTitle('✳ Claude Code')).toBe('');
    expect(nameFromTitle('◑ Count to 40')).toBe('Count to 40');
    expect(nameFromTitle(`${id.slice(0, 29)}... | ${id}`)).toBe('');
    expect(nameFromTitle(`${id.slice(0, 29)}... | Count to 40`)).toBe('Count to 40');
  });

  it('tell the start of the id of a Codex conversation', () => {
    expect(sessionFromTitle(`${id.slice(0, 29)}... | Count`)).toBe(id.slice(0, 29));
    expect(sessionFromTitle('Ready')).toBeUndefined();
  });
});
