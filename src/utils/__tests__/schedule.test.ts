import { describe, expect, it } from 'vitest';
import { fromCron, toCron } from '../schedule';

describe('schedule', () => {
  it.each([
    ['5 * * * *', 'hourly'], ['30 7 * * *', 'daily'], ['0 9 * * 1-5', 'weekdays'], ['15 18 * * 0', 'weekly'],
    ['*/20 * * * *', 'cron'], ['0 9 1 * *', 'cron'], ['0 9,18 * * *', 'cron'], ['0 9 * * 1,3', 'cron'],
  ])('shows %s as %s and keeps it', (cron, kind) => {
    const when = fromCron(cron);
    expect(when.kind).toBe(kind);
    expect(toCron(when)).toBe(cron);
  });
});
