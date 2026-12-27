import React, { useState } from 'react';
import { Box, Button, Link } from '@mui/material';
import { FolderOutlined, WarningAmberOutlined } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { undoMemory, type Bot, type MemoryChange } from '../../api/botApi';
import { getRevealMenuLabelKey, revealInFileManager } from '../../utils/revealInFileManager';
import { Nothing, Section, useAct, useTime } from './parts';

const FILES = ['SOUL.md', 'MEMORY.md'] as const;

const Change: React.FC<{ bot: Bot; change: MemoryChange }> = ({ bot, change }) => {
  const { t } = useTranslation();
  const time = useTime();
  const { act, waiting, problem } = useAct();
  const lines = (of: string[], sign: string, color: string) => of.map((line, at) => (
    <Box key={sign + at} sx={{ color, overflowWrap: 'anywhere' }}>{sign} {line.replace(/^- /, '')}</Box>
  ));
  return (
    <Box sx={{ borderBottom: 1, borderColor: 'divider', py: 0.625, fontSize: '0.8125rem' }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, fontSize: '0.75rem', color: 'text.secondary' }}>
        <Box component="span" sx={{ flex: 1 }}>{time(change.at)} · {t(`bots.cause_${change.cause}`)}</Box>
        {change.added.length + change.removed.length > 0 && <Button size="small" disabled={waiting} onClick={() => void act(() => undoMemory(bot.id, change.id))}>{t('bots.undo')}</Button>}
      </Box>
      {lines(change.added, '+', 'success.main')}
      {lines(change.removed, '−', 'error.main')}
      {change.restored.length > 0 && <Box sx={{ color: 'text.secondary', fontSize: '0.75rem', mt: 0.25 }}>{t('bots.restored')}</Box>}
      {lines(change.restored, '↺', 'text.secondary')}
      {change.secret && <Box sx={{ display: 'flex', gap: 0.5, color: 'warning.main', fontSize: '0.75rem' }}><WarningAmberOutlined sx={{ fontSize: 16 }} />{t('bots.secret')}</Box>}
      {problem}
    </Box>
  );
};

const BotMemory: React.FC<{ bot: Bot; history: MemoryChange[]; onOpenFile: (path: string) => void }> = ({ bot, history, onOpenFile }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <Section title={t('bots.files')}>
      {FILES.map((file) => (
        <Box key={file} sx={{ display: 'flex', alignItems: 'baseline', gap: 1.5, py: 0.5, fontSize: '0.8125rem' }}>
          <Link component="button" onClick={() => onOpenFile(`${bot.dir}/${file}`)} sx={{ fontSize: 'inherit', width: 90, textAlign: 'left' }}>{file}</Link>
          <Box component="span" sx={{ color: 'text.secondary' }}>{file === 'SOUL.md' ? t('bots.soul') : t('bots.memory', { count: bot.memoryLines })}</Box>
        </Box>
      ))}
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 2, mt: 0.5 }}>
        <Button size="small" color="inherit" startIcon={<FolderOutlined />} sx={{ fontSize: '0.75rem', textTransform: 'none' }} onClick={() => void revealInFileManager(`${bot.dir}/SOUL.md`).catch(() => {})}>
          {t(getRevealMenuLabelKey())}
        </Button>
        <Link component="button" onClick={() => setOpen(!open)} sx={{ fontSize: '0.75rem' }}>{t(open ? 'bots.hideHistory' : 'bots.showHistory')}</Link>
      </Box>
      {open && history.map((change) => <Change key={change.id} bot={bot} change={change} />)}
      {open && history.length === 0 && <Nothing>{t('bots.noHistory')}</Nothing>}
    </Section>
  );
};

export default BotMemory;
