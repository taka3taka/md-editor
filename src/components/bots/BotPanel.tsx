import React, { useEffect } from 'react';
import { Box, ButtonBase, IconButton, Tooltip, Typography } from '@mui/material';
import { Add } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { onBotsChanged } from '../../api/botApi';
import { AGENTS } from '../../utils/agents';
import { botStore, hasBots, useBotState } from '../../utils/botStore';
import { useTerminalState } from '../../utils/terminalStore';
import { AgentIcon } from '../AgentMenu';
import Spinner from '../Spinner';

export const BOT_PANEL_WIDTH_PX = 180;
/** Whether an agent waits to be trusted only shows with time. */
const RELOAD_MS = 5000;

/** Keeps the bots up to date, whether their list is shown or not. */
export const useBots = () => {
  const { visible } = useBotState();
  const { tabs } = useTerminalState();
  const needed = hasBots() && (visible || tabs.some((tab) => tab.agent?.bot));
  useEffect(() => {
    if (!needed) return;
    void botStore.load();
    const listening = onBotsChanged(() => { void botStore.load(); });
    const timer = setInterval(() => {
      if (botStore.get().bots?.some(({ chat }) => chat !== 'closed')) void botStore.load();
    }, RELOAD_MS);
    return () => {
      clearInterval(timer);
      void listening.then((stop) => stop(), () => {});
    };
  }, [needed]);
};

/** The list of bots, left of everything else. */
const BotPanel: React.FC = () => {
  const { t } = useTranslation();
  const { visible, bots, error, selected } = useBotState();
  const { tabs, activity } = useTerminalState();
  if (!visible) return null;
  return (
    <Box component="nav" aria-label={t('bots.title')} sx={{ width: BOT_PANEL_WIDTH_PX, flexShrink: 0, display: 'flex', flexDirection: 'column', borderRight: 1, borderColor: 'divider', bgcolor: 'background.paper', overflow: 'hidden' }}>
      <Box sx={{ display: 'flex', alignItems: 'center', pl: 1.5, pr: 0.5, minHeight: 32 }}>
        <Typography sx={{ flex: 1, fontSize: '0.75rem', fontWeight: 600 }}>{t('bots.title')}</Typography>
        <Tooltip title={t('bots.new')}>
          <IconButton size="small" aria-label={t('bots.new')} onClick={() => botStore.ask()}><Add sx={{ fontSize: 18 }} /></IconButton>
        </Tooltip>
      </Box>
      <Box sx={{ flex: 1, overflowY: 'auto' }}>
        {error && <Typography color="error" sx={{ px: 1.5, fontSize: '0.75rem', overflowWrap: 'anywhere' }}>{error}</Typography>}
        {bots?.length === 0 && <Typography color="text.secondary" sx={{ px: 1.5, fontSize: '0.75rem' }}>{t('bots.none')}</Typography>}
        {bots?.map((bot) => {
          const tab = tabs.find((other) => other.agent?.bot === bot.id);
          const busy = bot.running || (tab && activity[tab.key]?.busy);
          return (
            <ButtonBase
              key={bot.id}
              aria-current={bot.id === selected || undefined}
              onClick={() => botStore.select(bot.id)}
              sx={{
                display: 'flex', width: '100%', justifyContent: 'flex-start', gap: 1, px: 1.5, minHeight: 30, fontSize: '0.8125rem',
                bgcolor: bot.id === selected ? 'action.selected' : undefined, '&:hover': { bgcolor: 'action.hover' },
              }}
            >
              {busy
                ? <Spinner size={14} color={AGENTS[bot.agent].color} label={t('terminal.busy')} />
                : <AgentIcon kind={bot.agent} size={14} title={AGENTS[bot.agent].name} />}
              <Box component="span" title={bot.name} sx={{ flex: 1, minWidth: 0, textAlign: 'left', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', opacity: tab ? 1 : 0.7 }}>
                {bot.name}
              </Box>
              {bot.attention > 0 && (
                <Box component="span" aria-label={t('bots.attention', { count: bot.attention })} sx={{ bgcolor: 'warning.main', color: 'warning.contrastText', borderRadius: '3px', px: 0.5, minWidth: 16, fontSize: '0.6875rem', lineHeight: '16px' }}>
                  {bot.attention}
                </Box>
              )}
            </ButtonBase>
          );
        })}
      </Box>
    </Box>
  );
};

export default BotPanel;
