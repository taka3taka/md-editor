import React from 'react';
import { Alert, Box, Button, IconButton, Link, Tooltip, Typography } from '@mui/material';
import { Close, FolderOutlined, SettingsOutlined, TerminalOutlined } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { AGENTS } from '../../utils/agents';
import { botStore, useBotState } from '../../utils/botStore';
import { getRevealMenuLabelKey, revealInFileManager } from '../../utils/revealInFileManager';

const FILES = ['SOUL.md', 'MEMORY.md'] as const;

/** The page of the chosen bot, in place of the files. */
const BotHome: React.FC<{ onOpenFile: (path: string) => void }> = ({ onOpenFile }) => {
  const { t } = useTranslation();
  const { bots, selected } = useBotState();
  const bot = bots?.find(({ id }) => id === selected);
  if (!bot) return null;
  const about = [AGENTS[bot.agent].name, bot.model, t(`bots.permission_${bot.permission}`)].filter(Boolean).join(' · ');
  return (
    <Box component="section" aria-label={bot.name} sx={{ flex: 1, minWidth: 0, overflowY: 'auto', px: 3, py: 2 }}>
      <Box sx={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 1, mb: 2 }}>
        <Box sx={{ flex: '1 1 160px', minWidth: 0 }}>
          <Typography component="h2" sx={{ fontSize: '1.125rem', fontWeight: 600, overflowWrap: 'anywhere' }}>{bot.name}</Typography>
          <Typography color="text.secondary" sx={{ fontSize: '0.75rem' }}>{about}</Typography>
        </Box>
        <Button size="small" variant="contained" startIcon={<TerminalOutlined />} onClick={() => botStore.openChat(bot)}>
          {t(bot.chat === 'closed' ? 'bots.openChat' : 'bots.showChat')}
        </Button>
        <Button size="small" startIcon={<SettingsOutlined />} onClick={() => botStore.ask(bot.id)}>{t('bots.settings')}</Button>
        <Tooltip title={t('bots.close')}>
          <IconButton size="small" aria-label={t('bots.close')} onClick={() => botStore.select(null)}><Close sx={{ fontSize: 18 }} /></IconButton>
        </Tooltip>
      </Box>
      {bot.chat === 'silent' && <Alert severity="warning" sx={{ mb: 2, fontSize: '0.8125rem' }}>{t(`bots.silent_${bot.agent}`)}</Alert>}
      <Typography component="h3" sx={{ fontSize: '0.8125rem', fontWeight: 600, mb: 0.5 }}>{t('bots.files')}</Typography>
      {FILES.map((file) => (
        <Box key={file} sx={{ display: 'flex', alignItems: 'baseline', gap: 1.5, py: 0.5, fontSize: '0.8125rem' }}>
          <Link component="button" onClick={() => onOpenFile(`${bot.dir}/${file}`)} sx={{ fontSize: 'inherit', width: 90, textAlign: 'left' }}>{file}</Link>
          <Box component="span" sx={{ color: 'text.secondary' }}>
            {file === 'SOUL.md' ? t('bots.soul') : t('bots.memory', { count: bot.memoryLines })}
          </Box>
        </Box>
      ))}
      <Button size="small" color="inherit" startIcon={<FolderOutlined />} sx={{ mt: 1, fontSize: '0.75rem', textTransform: 'none' }} onClick={() => void revealInFileManager(`${bot.dir}/SOUL.md`).catch(() => {})}>
        {t(getRevealMenuLabelKey())}
      </Button>
    </Box>
  );
};

export default BotHome;
