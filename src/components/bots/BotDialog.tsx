import React, { useEffect, useState } from 'react';
import { Alert, Autocomplete, Button, Dialog, DialogActions, DialogContent, DialogTitle, MenuItem, Stack, TextField } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { BOT_PERMISSIONS, type BotSettings } from '../../api/botApi';
import { AGENTS, type AgentKind } from '../../utils/agents';
import { botStore, useBotState } from '../../utils/botStore';

/** Gemini takes hooks only from a plugin. */
const KINDS: AgentKind[] = ['claude', 'codex'];
const NEW: BotSettings = { name: '', agent: 'claude', model: '', effort: '', permission: 'ask', workDirs: '' };
/** What the Rust side finds wrong, by its name in the translations. */
const PROBLEMS = ['invalidName', 'invalidFolder', 'missingFolder', 'deleted', 'ownFolder'];

/** The settings of a new bot, or of one that is there. */
const BotDialog: React.FC = () => {
  const { t } = useTranslation();
  const { dialog, bots } = useBotState();
  const id = dialog?.id;
  const [settings, setSettings] = useState(NEW);
  const [role, setRole] = useState('');
  const [error, setError] = useState('');
  const [waiting, setWaiting] = useState(false);
  const [removing, setRemoving] = useState(false);

  useEffect(() => {
    if (!dialog) return;
    const bot = botStore.get().bots?.find((other) => other.id === dialog.id);
    setSettings(bot ? { name: bot.name, agent: bot.agent, model: bot.model, effort: bot.effort, permission: bot.permission, workDirs: bot.workDirs } : NEW);
    setRole('');
    setError('');
    setRemoving(false);
  }, [dialog]);

  const run = async (work: () => Promise<void>) => {
    setWaiting(true);
    setError('');
    try {
      await work();
    } catch (reason) {
      const text = String(reason);
      setError(PROBLEMS.includes(text) ? t(`bots.${text}`) : text);
    } finally {
      setWaiting(false);
    }
  };
  const save = (event: React.FormEvent) => {
    event.preventDefault();
    void run(() => (id ? botStore.update(id, settings) : botStore.create(settings, role)));
  };
  const change = (part: Partial<BotSettings>) => setSettings((current) => ({ ...current, ...part }));
  const field = (key: keyof BotSettings) => ({
    label: t(`bots.${key}`),
    value: settings[key],
    size: 'small' as const,
    fullWidth: true,
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => change({ [key]: e.target.value }),
  });
  const agent = AGENTS[settings.agent];
  const before = bots?.find((other) => other.id === id);

  return (
    <Dialog open={Boolean(dialog)} onClose={() => botStore.closeDialog()} maxWidth="sm" fullWidth>
      <form onSubmit={save}>
        <DialogTitle>{t(id ? 'bots.settings' : 'bots.new')}</DialogTitle>
        <DialogContent>
          <Stack spacing={1.5} sx={{ pt: 1 }}>
            <TextField {...field('name')} required autoFocus slotProps={{ htmlInput: { maxLength: 64 } }} />
            {!id && <TextField size="small" fullWidth multiline minRows={2} label={t('bots.role')} helperText={t('bots.roleHelp')} value={role} onChange={(e) => setRole(e.target.value)} />}
            <TextField {...field('agent')} select onChange={(e) => change({ agent: e.target.value as AgentKind, model: '', effort: '' })}>
              {KINDS.map((kind) => <MenuItem key={kind} value={kind}>{AGENTS[kind].name}</MenuItem>)}
            </TextField>
            <Stack direction="row" spacing={2}>
              <Autocomplete
                freeSolo
                fullWidth
                options={[...agent.models]}
                inputValue={settings.model}
                onInputChange={(_, model) => change({ model })}
                renderInput={(params) => <TextField {...params} size="small" label={t('claude.model')} placeholder={t('claude.default', { name: agent.name })} />}
              />
              <TextField {...field('effort')} label={t('claude.effort')} select SelectProps={{ displayEmpty: true }} InputLabelProps={{ shrink: true }}>
                <MenuItem value="">{t('claude.default', { name: agent.name })}</MenuItem>
                {agent.efforts.map((value) => <MenuItem key={value} value={value}>{value}</MenuItem>)}
              </TextField>
            </Stack>
            <TextField {...field('workDirs')} multiline minRows={2} helperText={t('bots.workDirsHelp')} />
            <TextField {...field('permission')} select helperText={t(`bots.permissionHelp_${settings.permission}`)}>
              {BOT_PERMISSIONS.map((value) => <MenuItem key={value} value={value}>{t(`bots.permission_${value}`)}</MenuItem>)}
            </TextField>
            {before && before.agent !== settings.agent && <Alert severity="warning" sx={{ py: 0, fontSize: '0.75rem' }}>{t('bots.agentNote')}</Alert>}
            {before && before.chat !== 'closed' && <Alert severity="info" sx={{ py: 0, fontSize: '0.75rem' }}>{t('bots.restartNote')}</Alert>}
            {removing && <Alert severity="warning" sx={{ py: 0, fontSize: '0.75rem' }}>{t('bots.deleteNote')}</Alert>}
            {error && <Alert severity="error" sx={{ py: 0, fontSize: '0.75rem' }}>{error}</Alert>}
          </Stack>
        </DialogContent>
        <DialogActions>
          {id && (
            <Button color="error" disabled={waiting} sx={{ mr: 'auto' }} onClick={() => { if (removing) void run(() => botStore.remove(id)); else setRemoving(true); }}>
              {t(removing ? 'bots.deleteConfirm' : 'bots.delete')}
            </Button>
          )}
          <Button onClick={() => botStore.closeDialog()}>{t('claude.cancel')}</Button>
          <Button type="submit" variant="contained" disabled={waiting || !settings.name.trim()}>{t(id ? 'claude.save' : 'bots.create')}</Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

export default BotDialog;
