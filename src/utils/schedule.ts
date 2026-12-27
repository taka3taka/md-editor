/** The kinds of schedule that need no cron from the user. */
export const SCHEDULE_KINDS = ['hourly', 'daily', 'weekdays', 'weekly', 'cron'] as const;
export type ScheduleKind = (typeof SCHEDULE_KINDS)[number];

export interface When {
  kind: ScheduleKind;
  /** `09:00`; only the minutes count for `hourly`. */
  time: string;
  /** Sunday is 0. */
  weekday: number;
  cron: string;
}

export const NEW_WHEN: When = { kind: 'weekdays', time: '09:00', weekday: 1, cron: '0 9 * * 1-5' };

export const toCron = ({ kind, time, weekday, cron }: When): string => {
  if (kind === 'cron') return cron.trim();
  const [hour, minute] = time.split(':').map(Number);
  if (kind === 'hourly') return `${minute} * * * *`;
  return `${minute} ${hour} * * ${{ daily: '*', weekdays: '1-5', weekly: weekday }[kind]}`;
};

/** The simplest way to show a cron. */
export const fromCron = (cron: string): When => {
  const when = { ...NEW_WHEN, kind: 'cron' as ScheduleKind, cron };
  const [minute, hour, day, month, weekday, ...more] = cron.split(' ');
  if (!/^\d{1,2}$/.test(minute) || day !== '*' || month !== '*' || more.length > 0) return when;
  if (hour === '*') return weekday === '*' ? { ...when, kind: 'hourly', time: `09:${minute.padStart(2, '0')}` } : when;
  if (!/^\d{1,2}$/.test(hour)) return when;
  const time = `${hour.padStart(2, '0')}:${minute.padStart(2, '0')}`;
  if (weekday === '*') return { ...when, kind: 'daily', time };
  if (weekday === '1-5') return { ...when, kind: 'weekdays', time };
  if (/^[0-7]$/.test(weekday)) return { ...when, kind: 'weekly', time, weekday: Number(weekday) % 7 };
  return when;
};

/** The name of a day of the week, in the language of the page. */
export const weekdayName = (weekday: number, language: string) =>
  // A Sunday
  new Date(2027, 0, 3 + weekday).toLocaleDateString(language, { weekday: 'long' });
