import React, { useEffect, useState } from 'react';
import { Alert, Box, Button, ButtonBase, Dialog, DialogActions, DialogContent, DialogTitle, Link, MenuItem, Stack, Switch, TextField } from '@mui/material';
import { Add, KeyboardArrowDown, KeyboardArrowRight } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { allowTool, enableSchedule, removeSchedule, runNow, saveSchedule, stopRun, type Bot, type BotRun, type BotSchedule } from '../../api/botApi';
import { NEW_WHEN, SCHEDULE_KINDS, fromCron, toCron, weekdayName, type ScheduleKind } from '../../utils/schedule';
import { Lines, Nothing, Section, useAct, useTime } from './parts';

/** When a schedule runs, in words. */
const useWhen = () => {
  const { t, i18n } = useTranslation();
  return (cron: string) => {
    const when = fromCron(cron);
    return t(`bots.when_${when.kind}`, { time: when.time, minute: when.time.slice(3), weekday: weekdayName(when.weekday, i18n.language), cron });
  };
};

const ScheduleDialog: React.FC<{ bot: Bot; schedule: BotSchedule | null; onClose: () => void }> = ({ bot, schedule, onClose }) => {
  const { t, i18n } = useTranslation();
  const { act, waiting, problem } = useAct();
  const [title, setTitle] = useState(schedule?.title ?? '');
  const [prompt, setPrompt] = useState(schedule?.prompt ?? '');
  const [when, setWhen] = useState(schedule ? fromCron(schedule.cron) : NEW_WHEN);
  const [removing, setRemoving] = useState(false);
  const run = async (work: () => Promise<unknown>) => { if (await act(work)) onClose(); };
  const save = (event: React.FormEvent) => {
    event.preventDefault();
    void run(() => saveSchedule(bot.id, schedule?.id ?? null, { title, prompt, cron: toCron(when), enabled: schedule?.enabled ?? true }));
  };
  const small = { size: 'small' as const, fullWidth: true };
  return (
    <Dialog open onClose={onClose} maxWidth="sm" fullWidth>
      <form onSubmit={save}>
        <DialogTitle>{t(schedule ? 'bots.editSchedule' : 'bots.newSchedule')}</DialogTitle>
        <DialogContent>
          <Stack spacing={1.5} sx={{ pt: 1 }}>
            <TextField {...small} label={t('bots.scheduleTitle')} value={title} onChange={(e) => setTitle(e.target.value)} required autoFocus slotProps={{ htmlInput: { maxLength: 100 } }} />
            <TextField {...small} label={t('bots.schedulePrompt')} value={prompt} onChange={(e) => setPrompt(e.target.value)} required multiline minRows={3} maxRows={12} helperText={t('bots.schedulePromptHelp')} />
            <Stack direction="row" spacing={2}>
              <TextField {...small} select label={t('bots.scheduleKind')} value={when.kind} onChange={(e) => setWhen({ ...when, kind: e.target.value as ScheduleKind, cron: toCron(when) })}>
                {SCHEDULE_KINDS.map((kind) => <MenuItem key={kind} value={kind}>{t(`bots.kind_${kind}`)}</MenuItem>)}
              </TextField>
              {when.kind === 'weekly' && (
                <TextField {...small} select label={t('bots.weekday')} value={when.weekday} onChange={(e) => setWhen({ ...when, weekday: Number(e.target.value) })}>
                  {[1, 2, 3, 4, 5, 6, 0].map((day) => <MenuItem key={day} value={day}>{weekdayName(day, i18n.language)}</MenuItem>)}
                </TextField>
              )}
              {when.kind === 'hourly' && (
                <TextField {...small} type="number" label={t('bots.minute')} value={Number(when.time.slice(3))} required slotProps={{ htmlInput: { min: 0, max: 59 } }}
                  onChange={(e) => setWhen({ ...when, time: `09:${String(Math.min(59, Math.max(0, Number(e.target.value)))).padStart(2, '0')}` })} />
              )}
              {when.kind === 'cron' && <TextField {...small} label="cron" value={when.cron} onChange={(e) => setWhen({ ...when, cron: e.target.value })} required helperText={t('bots.cronHelp')} />}
              {['daily', 'weekdays', 'weekly'].includes(when.kind) && <TextField {...small} type="time" label={t('bots.time')} value={when.time} onChange={(e) => setWhen({ ...when, time: e.target.value })} required InputLabelProps={{ shrink: true }} />}
            </Stack>
            <Alert severity="info" sx={{ py: 0, fontSize: '0.75rem' }}>{t('bots.scheduleNote')}</Alert>
            {problem}
          </Stack>
        </DialogContent>
        <DialogActions>
          {schedule && (
            <Button color="error" disabled={waiting} sx={{ mr: 'auto' }} onClick={() => { if (removing) void run(() => removeSchedule(bot.id, schedule.id)); else setRemoving(true); }}>
              {t(removing ? 'bots.deleteConfirm' : 'bots.delete')}
            </Button>
          )}
          <Button onClick={onClose}>{t('claude.cancel')}</Button>
          <Button type="submit" variant="contained" disabled={waiting}>{t('claude.save')}</Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

const RunRow: React.FC<{ bot: Bot; run: BotRun; allowed: string[] }> = ({ bot, run, allowed }) => {
  const { t } = useTranslation();
  const time = useTime();
  const { act, waiting, problem } = useAct();
  const [open, setOpen] = useState(false);
  const active = run.status === 'waiting' || run.status === 'running';
  const minutes = run.startedAt && run.endedAt ? Math.max(1, Math.round((run.endedAt - run.startedAt) / 60)) : null;
  const failed = run.status === 'failed';
  return (
    <Box sx={{ borderBottom: 1, borderColor: 'divider' }}>
      <ButtonBase aria-expanded={open} onClick={() => setOpen(!open)} sx={{ width: '100%', justifyContent: 'flex-start', alignItems: 'baseline', gap: 1, py: 0.625, fontSize: '0.8125rem', textAlign: 'left' }}>
        {open ? <KeyboardArrowDown sx={{ fontSize: 16, alignSelf: 'center' }} /> : <KeyboardArrowRight sx={{ fontSize: 16, alignSelf: 'center' }} />}
        <Box component="span" sx={{ color: 'text.secondary', whiteSpace: 'nowrap' }}>{time(run.dueAt)}</Box>
        <Box component="span" sx={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{run.title}</Box>
        <Box component="span" sx={{ color: failed ? 'error.main' : 'text.secondary', fontSize: '0.75rem', whiteSpace: 'nowrap' }}>
          {t(`bots.run_${run.status}`)}{minutes !== null && ` · ${t('bots.minutes', { count: minutes })}`}
        </Box>
      </ButtonBase>
      {open && (
        <Box sx={{ pl: 3, pb: 1 }}>
          <Lines muted={!run.result}>{failed ? t(`bots.${run.result}`, { defaultValue: run.result }) : run.result || t(`bots.runNote_${run.status}`, { defaultValue: '' })}</Lines>
          {run.denied.length > 0 && <Box sx={{ mt: 1, fontSize: '0.75rem', fontWeight: 600 }}>{t('bots.denied')}</Box>}
          {run.denied.map(([tool, detail, canAllow]) => (
            <Box key={`${tool} ${detail}`} sx={{ display: 'flex', alignItems: 'center', gap: 1, fontSize: '0.75rem' }}>
              <Box component="code" sx={{ flex: 1, minWidth: 0, overflowWrap: 'anywhere' }}>{tool} {detail}</Box>
              {canAllow && !allowed.includes(tool) && <Button size="small" disabled={waiting} onClick={() => void act(() => allowTool(bot.id, tool, true))}>{t('bots.allow')}</Button>}
            </Box>
          ))}
          {active && <Button size="small" color="error" disabled={waiting} onClick={() => void act(() => stopRun(bot.id, run.id))}>{t('bots.stop')}</Button>}
          {problem}
        </Box>
      )}
    </Box>
  );
};

/** What the bot does by itself, and what came of it. */
const BotSchedules: React.FC<{ bot: Bot; schedules: BotSchedule[]; runs: BotRun[]; allowed: string[] }> = ({ bot, schedules, runs, allowed }) => {
  const { t } = useTranslation();
  const when = useWhen();
  const time = useTime();
  const { act, waiting, problem } = useAct();
  const [dialog, setDialog] = useState<{ schedule: BotSchedule | null } | null>(null);
  const [all, setAll] = useState(false);
  useEffect(() => { setDialog(null); setAll(false); }, [bot.id]);
  const shown = all ? runs : runs.slice(0, 5);
  return (
    <>
      <Section title={t('bots.schedules')} action={<Button size="small" startIcon={<Add />} onClick={() => setDialog({ schedule: null })}>{t('bots.newSchedule')}</Button>}>
        {schedules.map((schedule) => (
          <Box key={schedule.id} sx={{ display: 'flex', alignItems: 'center', gap: 1, fontSize: '0.8125rem', borderBottom: 1, borderColor: 'divider', minHeight: 40 }}>
            <Switch size="small" checked={schedule.enabled} disabled={waiting} slotProps={{ input: { 'aria-label': schedule.title } }} onChange={(e) => void act(() => enableSchedule(bot.id, schedule.id, e.target.checked))} />
            <Box sx={{ flex: 1, minWidth: 0 }}>
              <Link component="button" onClick={() => setDialog({ schedule })} sx={{ fontSize: 'inherit', textAlign: 'left', overflowWrap: 'anywhere' }}>{schedule.title}</Link>
              <Box sx={{ color: 'text.secondary', fontSize: '0.75rem' }}>
                {when(schedule.cron)}
                {schedule.enabled && schedule.nextAt && ` · ${t('bots.next', { time: time(schedule.nextAt) })}`}
                {!schedule.enabled && schedule.byBot && ` · ${t('bots.proposed')}`}
                {!schedule.enabled && schedule.failures > 0 && ` · ${t('bots.stoppedFailing')}`}
              </Box>
            </Box>
            <Button size="small" disabled={waiting} onClick={() => void act(() => runNow(bot.id, schedule.id))}>{t('bots.runNow')}</Button>
          </Box>
        ))}
        {schedules.length === 0 && <Nothing>{t('bots.noSchedules')}</Nothing>}
        {allowed.map((tool) => (
          <Box key={tool} sx={{ display: 'flex', alignItems: 'center', gap: 1, fontSize: '0.75rem', color: 'text.secondary' }}>
            <Box component="span" sx={{ flex: 1, minWidth: 0, overflowWrap: 'anywhere' }}>{t('bots.allowed', { tool })}</Box>
            <Button size="small" disabled={waiting} onClick={() => void act(() => allowTool(bot.id, tool, false))}>{t('bots.disallow')}</Button>
          </Box>
        ))}
        {problem}
      </Section>
      {runs.length > 0 && (
        <Section title={t('bots.runs')}>
          {shown.map((run) => <RunRow key={run.id} bot={bot} run={run} allowed={allowed} />)}
          {runs.length > 5 && <Link component="button" onClick={() => setAll(!all)} sx={{ fontSize: '0.75rem', mt: 0.5 }}>{t(all ? 'bots.showFewer' : 'bots.showMore')}</Link>}
        </Section>
      )}
      {dialog && <ScheduleDialog bot={bot} schedule={dialog.schedule} onClose={() => setDialog(null)} />}
    </>
  );
};

export default BotSchedules;
