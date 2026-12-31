import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Alert, Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { declineProposal, type BotProposal as Proposal } from '../../api/botApi';
import { AGENTS } from '../../utils/agents';
import { botStore, useBotState } from '../../utils/botStore';
import { Lines, Section, useAct, useWhen } from './parts';

const Row: React.FC<{ name: string; children: React.ReactNode }> = ({ name, children }) => (
  <Box sx={{ display: 'grid', gridTemplateColumns: '8.5rem 1fr', gap: 1, fontSize: '0.8125rem', py: 0.25 }}>
    <Box sx={{ color: 'text.secondary' }}>{name}</Box>
    <Box sx={{ minWidth: 0, overflowWrap: 'anywhere', whiteSpace: 'pre-wrap' }}>{children}</Box>
  </Box>
);

/** All that would happen, as the user has to know it before allowing it. */
const Content: React.FC<{ proposal: Proposal }> = ({ proposal: { id, plan, botName, before, known } }) => {
  const { t } = useTranslation();
  const when = useWhen();
  const { act, waiting, problem } = useAct();
  // Nothing may be allowed that was out of sight
  const [seen, setSeen] = useState(false);
  const content = useRef<HTMLDivElement>(null);
  const look = useCallback(() => {
    const box = content.current;
    if (box && box.scrollTop + box.clientHeight >= box.scrollHeight - 4) setSeen(true);
  }, []);
  useEffect(() => {
    // Not before it has its size
    const frame = requestAnimationFrame(look);
    window.addEventListener('resize', look);
    return () => { cancelAnimationFrame(frame); window.removeEventListener('resize', look); };
  }, [look]);
  return (
    <>
      <DialogTitle>{botName === null ? t('bots.proposalNew') : t('bots.proposalFor', { name: botName })}</DialogTitle>
      <DialogContent dividers ref={content} onScroll={look}>
        {botName === null && (
          <Section title={t('bots.settings')}>
            <Row name={t('bots.name')}>{plan.name}</Row>
            <Row name={t('bots.role')}>{plan.role}</Row>
            <Row name={t('bots.agent')}>{[AGENTS[plan.agent].name, plan.model, plan.effort].filter(Boolean).join(' · ')}</Row>
            {plan.workDirs && <Row name={t('bots.workDirs')}>{plan.workDirs}</Row>}
            <Row name={t('bots.permission')}>{t('bots.permission_ask')}</Row>
          </Section>
        )}
        {plan.commands.length > 0 && (
          <Section title={t('bots.commands')}>
            {plan.commands.map((command, at) => (
              <Box key={at} sx={{ py: 0.5, fontSize: '0.75rem' }}>
                <Box component="code" sx={{ overflowWrap: 'anywhere', whiteSpace: 'pre-wrap' }}>{command}</Box>
                {known[at] !== null && <Box sx={{ color: known[at] ? 'text.secondary' : 'error.main' }}>{t(known[at] ? 'bots.proposalKnown' : 'bots.proposalKnownChanged')}</Box>}
              </Box>
            ))}
            <Alert severity="warning" sx={{ py: 0, mt: 0.5, fontSize: '0.75rem' }}>{t('bots.proposalCommands')}</Alert>
          </Section>
        )}
        {plan.schedules.map((schedule, at) => (
          <Section key={at} title={t(before[at] ? 'bots.proposalChange' : 'bots.newSchedule')}>
            {before[at] && <Row name={t('bots.proposalBefore')}>{`${before[at].title} · ${when(before[at].cron)}\n${before[at].prompt}`}</Row>}
            <Row name={t('bots.scheduleTitle')}>{schedule.title}</Row>
            <Row name={t('bots.scheduleKind')}>{when(schedule.cron)}</Row>
            <Row name={t('bots.schedulePrompt')}>{schedule.prompt}</Row>
          </Section>
        ))}
        <Section title={t('bots.proposalReason')}><Lines>{plan.reason}</Lines></Section>
        <Typography color="text.secondary" sx={{ fontSize: '0.75rem' }}>{t('bots.proposalNote')}</Typography>
        {problem}
      </DialogContent>
      <DialogActions>
        <Button color="error" disabled={waiting} sx={{ mr: 'auto' }} onClick={() => void act(async () => { await declineProposal(id); botStore.look(null); await botStore.load(); })}>{t('bots.proposalDecline')}</Button>
        {!seen && <Typography color="text.secondary" sx={{ fontSize: '0.75rem' }}>{t('bots.proposalRead')}</Typography>}
        <Button onClick={() => botStore.look(null)}>{t('bots.proposalLater')}</Button>
        <Button variant="contained" disabled={waiting || !seen} onClick={() => void act(() => botStore.allow(id))}>{t('bots.proposalAllow')}</Button>
      </DialogActions>
    </>
  );
};

/** What an agent proposed, to allow or decline it. */
const BotProposal: React.FC = () => {
  const { proposals, proposal } = useBotState();
  const shown = proposals.find(({ id }) => id === proposal);
  return <Dialog open={Boolean(shown)} onClose={() => botStore.look(null)} maxWidth="sm" fullWidth>{shown && <Content key={shown.id} proposal={shown} />}</Dialog>;
};

export default BotProposal;
