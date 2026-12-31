import React, { useCallback, useEffect, useState } from 'react';
import { Alert, Box, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { onBotsChanged, readBotPage, type BotPage } from '../../api/botApi';
import { fromCron, weekdayName } from '../../utils/schedule';

/** When a schedule runs, in words. */
export const useWhen = () => {
  const { t, i18n } = useTranslation();
  return (cron: string) => {
    const when = fromCron(cron);
    return t(`bots.when_${when.kind}`, { time: when.time, minute: when.time.slice(3), weekday: weekdayName(when.weekday, i18n.language), cron });
  };
};

/** All that is shown of a bot, read again whenever something changes. */
export const useBotPage = (id: string) => {
  const [page, setPage] = useState<BotPage>();
  useEffect(() => {
    let current = true;
    setPage(undefined);
    const load = () => { void readBotPage(id).then((read) => { if (current) setPage(read); }, () => {}); };
    load();
    const listening = onBotsChanged(load);
    return () => {
      current = false;
      void listening.then((stop) => stop(), () => {});
    };
  }, [id]);
  return page;
};

/** Does something for the user, and says in words why it did not work. */
export const useAct = () => {
  const { t } = useTranslation();
  const [error, setError] = useState('');
  const [waiting, setWaiting] = useState(false);
  const act = useCallback(async (work: () => Promise<unknown>) => {
    setWaiting(true);
    setError('');
    try {
      await work();
      return true;
    } catch (reason) {
      setError(t(`bots.${reason}`, { defaultValue: String(reason) }));
      return false;
    } finally {
      setWaiting(false);
    }
  }, [t]);
  const problem = error && <Alert severity="error" sx={{ py: 0, my: 1, fontSize: '0.75rem' }}>{error}</Alert>;
  return { act, waiting, problem };
};

export const Section: React.FC<{ title: string; action?: React.ReactNode; children: React.ReactNode }> = ({ title, action, children }) => (
  <Box component="section" aria-label={title} sx={{ mb: 2.5 }}>
    <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, minHeight: 30, borderBottom: 1, borderColor: 'divider', mb: 0.5 }}>
      <Typography component="h3" sx={{ flex: 1, fontSize: '0.8125rem', fontWeight: 600 }}>{title}</Typography>
      {action}
    </Box>
    {children}
  </Box>
);

export const Nothing: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <Typography color="text.secondary" sx={{ py: 0.5, fontSize: '0.75rem' }}>{children}</Typography>
);

/** Text with its own line breaks. */
export const Lines: React.FC<{ children: React.ReactNode; muted?: boolean }> = ({ children, muted }) => (
  <Box sx={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere', fontSize: '0.8125rem', color: muted ? 'text.secondary' : undefined }}>{children}</Box>
);

export const useTime = () => {
  const { i18n } = useTranslation();
  return (seconds: number) => new Date(seconds * 1000).toLocaleString(i18n.language, { month: 'numeric', day: 'numeric', weekday: 'short', hour: '2-digit', minute: '2-digit' });
};
