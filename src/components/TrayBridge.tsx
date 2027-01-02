import React, { useEffect, useState } from 'react';
import { Button, Dialog, DialogActions, DialogContent, DialogContentText, DialogTitle } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { loadCreateSettings } from '../api/createApi';
import { onRemoteMake } from '../api/remoteApi';
import { leaveApp, onTrayAction, tellTray, type Leaving } from '../api/trayApi';
import { AGENTS } from '../utils/agents';
import { hasBots, useBotState } from '../utils/botStore';
import { startMaking } from '../utils/createRequest';
import { terminalStore, useTerminalState } from '../utils/terminalStore';
import { CreateDialog } from './CreateButton';

const WORDS = ['show', 'create', 'agents', 'busy', 'waiting', 'made', 'phoneOn', 'phoneReady', 'phoneOff', 'restart', 'swap', 'quit'] as const;

/** Tells the icon in the menu bar what the agents do, and does what is chosen there or asked for by a phone. */
const TrayBridge: React.FC = () => {
  const { t } = useTranslation();
  const { tabs, activity } = useTerminalState();
  const { bots, proposals } = useBotState();
  const [creating, setCreating] = useState(false);
  const [leaving, setLeaving] = useState<Leaving | null>(null);

  const agents = tabs.flatMap(({ key, agent }) => {
    const { id, busy, title } = activity[key] ?? {};
    return agent && id !== undefined ? [{ id, name: agent.name || title || AGENTS[agent.kind].name, busy: Boolean(busy) }] : [];
  });
  const attention = bots?.reduce((sum, bot) => sum + bot.attention, proposals.length) ?? 0;
  const words = Object.fromEntries(WORDS.map((word) => [word, t(`tray.${word}`)]));
  const told = JSON.stringify({ agents, attention, words });
  useEffect(() => {
    if (hasBots()) void tellTray(JSON.parse(told)).catch(() => {});
  }, [told]);

  useEffect(() => {
    if (!hasBots()) return;
    const listening = onTrayAction((action) => {
      if (action.type === 'create') setCreating(true);
      else if (action.type === 'ask') setLeaving(action.what);
      else {
        const { activity: now, tabs: open } = terminalStore.get();
        const tab = open.find(({ key }) => now[key]?.id === action.id);
        if (tab) terminalStore.show(tab.key);
      }
    });
    // A phone asked for it, and sees the terminal when it is there
    const making = onRemoteMake((kind, request) => {
      loadCreateSettings().then((settings) => startMaking(settings, kind, request)).catch((error) => console.error('Cannot make what a phone asked for:', error));
    });
    return () => { for (const heard of [listening, making]) void heard.then((stop) => stop(), () => {}); };
  }, []);

  const close = () => setLeaving(null);
  const busy = tabs.filter(({ key }) => activity[key]?.busy).length;
  return (
    <>
      {creating && <CreateDialog onClose={() => setCreating(false)} />}
      <Dialog open={leaving !== null} onClose={close} maxWidth="xs" fullWidth>
        {leaving && (
          <>
            <DialogTitle sx={{ fontSize: '1rem', pb: 1 }}>{t(leaving === 'quit' ? 'tray.askQuit' : 'tray.askRestart')}</DialogTitle>
            <DialogContent>
              {busy > 0 && <DialogContentText color="error" sx={{ mb: 1, fontSize: '0.8125rem' }}>{t('tray.askBusy', { count: busy })}</DialogContentText>}
              <DialogContentText sx={{ fontSize: '0.8125rem' }}>{t('tray.askAgents')}</DialogContentText>
            </DialogContent>
            <DialogActions>
              <Button size="small" autoFocus onClick={close}>{t('claude.cancel')}</Button>
              <Button size="small" color="error" onClick={() => { void leaveApp(leaving); close(); }}>{t(`tray.${leaving}`)}</Button>
            </DialogActions>
          </>
        )}
      </Dialog>
    </>
  );
};

export default TrayBridge;
