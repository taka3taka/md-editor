import React, { useEffect, useState } from 'react';
import { Badge, Box, Divider, IconButton, ListItemIcon, ListItemText, Menu, MenuItem, Tooltip, Typography } from '@mui/material';
import { Add, HowToRegOutlined, SmartToyOutlined } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { onBotsChanged } from '../../api/botApi';
import { AGENTS } from '../../utils/agents';
import { botStore, hasBots, useBotState } from '../../utils/botStore';
import { useTerminalState } from '../../utils/terminalStore';
import { AgentIcon } from '../AgentMenu';
import Spinner from '../Spinner';

/** Whether an agent waits to be trusted only shows with time. */
const RELOAD_MS = 5000;

/** Keeps the bots up to date, as the button tells how much waits for the user. */
export const useBots = () => {
  useEffect(() => {
    if (!hasBots()) return;
    void botStore.load();
    const listening = onBotsChanged(() => { void botStore.load(); });
    const timer = setInterval(() => {
      if (botStore.get().bots?.some(({ chat }) => chat !== 'closed')) void botStore.load();
    }, RELOAD_MS);
    return () => {
      clearInterval(timer);
      void listening.then((stop) => stop(), () => {});
    };
  }, []);
};

/** Chooses the bot whose page is shown, or makes a new one. */
const BotMenuButton: React.FC<{ size?: 'small' | 'medium' }> = ({ size = 'medium' }) => {
  const { t } = useTranslation();
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const { bots, error, selected, proposals } = useBotState();
  const { tabs, activity } = useTerminalState();
  const attention = bots?.reduce((sum, bot) => sum + bot.attention, proposals.length) ?? 0;
  const label = attention ? `${t('bots.title')} (${t('bots.attention', { count: attention })})` : t('bots.title');
  const close = () => setMenu(null);
  if (!hasBots()) return null;
  return (
    <>
      <Tooltip title={label}>
        <IconButton size={size} color="inherit" aria-label={label} aria-haspopup="menu" onClick={(e) => { setMenu(e.currentTarget); void botStore.load(); }}>
          <Badge
            badgeContent={attention}
            color="warning"
            sx={{ '& .MuiBadge-badge': { borderRadius: '3px', height: 13, minWidth: 13, px: '3px', fontSize: '0.625rem', lineHeight: '13px' } }}
          >
            <SmartToyOutlined sx={{ fontSize: size === 'small' ? 18 : 24 }} />
          </Badge>
        </IconButton>
      </Tooltip>
      <Menu anchorEl={menu} open={Boolean(menu)} onClose={close} slotProps={{ paper: { sx: { minWidth: 200, maxWidth: 320 } } }}>
        {error && <Typography component="li" color="error" sx={{ px: 2, py: 0.5, fontSize: '0.75rem', overflowWrap: 'anywhere' }}>{error}</Typography>}
        {proposals.map(({ id, plan, botName }) => (
          <MenuItem key={`proposal ${id}`} dense onClick={() => { close(); botStore.look(id); }}>
            <ListItemIcon><HowToRegOutlined color="warning" sx={{ fontSize: 18 }} /></ListItemIcon>
            <ListItemText primary={t('bots.proposal')} secondary={botName ?? plan.name} slotProps={{ secondary: { noWrap: true } }} />
          </MenuItem>
        ))}
        {proposals.length > 0 && <Divider />}
        {bots?.length === 0 && <Typography component="li" color="text.secondary" sx={{ px: 2, py: 0.5, fontSize: '0.75rem' }}>{t('bots.none')}</Typography>}
        {bots?.map((bot) => {
          const tab = tabs.find((other) => other.agent?.bot === bot.id);
          const busy = bot.running || (tab && activity[tab.key]?.busy);
          return (
            <MenuItem key={bot.id} dense selected={bot.id === selected} onClick={() => { close(); botStore.select(bot.id); }}>
              <ListItemIcon>
                {busy
                  ? <Spinner size={16} color={AGENTS[bot.agent].color} label={t('terminal.busy')} />
                  : <AgentIcon kind={bot.agent} title={AGENTS[bot.agent].name} />}
              </ListItemIcon>
              <ListItemText title={bot.name} slotProps={{ primary: { noWrap: true } }}>{bot.name}</ListItemText>
              {bot.attention > 0 && (
                <Box component="span" aria-label={t('bots.attention', { count: bot.attention })} sx={{ ml: 1, bgcolor: 'warning.main', color: 'warning.contrastText', borderRadius: '3px', px: 0.5, minWidth: 16, textAlign: 'center', fontSize: '0.6875rem', lineHeight: '16px' }}>
                  {bot.attention}
                </Box>
              )}
            </MenuItem>
          );
        })}
        <Divider />
        <MenuItem dense onClick={() => { close(); botStore.ask(); }}>
          <ListItemIcon><Add sx={{ fontSize: 18 }} /></ListItemIcon>
          <ListItemText>{t('bots.new')}</ListItemText>
        </MenuItem>
      </Menu>
    </>
  );
};

export default BotMenuButton;
