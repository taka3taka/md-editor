import React from 'react';
import { Alert, Box, Button, IconButton, Tooltip, Typography } from '@mui/material';
import { Close, SettingsOutlined, TerminalOutlined } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import type { Bot } from '../../api/botApi';
import { AGENTS } from '../../utils/agents';
import { botStore, useBotState } from '../../utils/botStore';
import BotCommands from './BotCommands';
import BotItems from './BotItems';
import BotMemory from './BotMemory';
import BotSchedules from './BotSchedules';
import { useBotPage } from './parts';

type OpenFile = (path: string) => void;

const Page: React.FC<{ bot: Bot; onOpenFile: OpenFile }> = ({ bot, onOpenFile }) => {
  const { t } = useTranslation();
  const page = useBotPage(bot.id);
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
      {page && <BotItems bot={bot} items={page.items} />}
      {page && <BotSchedules bot={bot} schedules={page.schedules} runs={page.runs} allowed={page.allowed} />}
      {page && bot.agent === 'claude' && <BotCommands bot={bot} commands={page.commands} />}
      <BotMemory bot={bot} history={page?.history ?? []} onOpenFile={onOpenFile} />
    </Box>
  );
};

/** The page of the chosen bot, in place of the files. */
const BotHome: React.FC<{ onOpenFile: OpenFile }> = ({ onOpenFile }) => {
  const { bots, selected } = useBotState();
  const bot = bots?.find(({ id }) => id === selected);
  return bot ? <Page key={bot.id} bot={bot} onOpenFile={onOpenFile} /> : null;
};

export default BotHome;
