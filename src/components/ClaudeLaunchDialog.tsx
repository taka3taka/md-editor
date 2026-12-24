import React, { useEffect, useState } from 'react';
import { Autocomplete, Button, Dialog, DialogActions, DialogContent, DialogTitle, MenuItem, Stack, TextField } from '@mui/material';
import { useTranslation } from 'react-i18next';
import {
  EFFORTS, MODELS, PERMISSION_MODES, loadClaudeOptions, saveClaudeOptions, terminalStore, useTerminalState,
  type ClaudeOptions,
} from '../utils/terminalStore';

/** Settings for a new Claude Code terminal. The last ones used are filled in. */
const ClaudeLaunchDialog: React.FC = () => {
  const { t } = useTranslation();
  const { claudeDialog } = useTerminalState();
  const [options, setOptions] = useState<ClaudeOptions>(loadClaudeOptions);
  const [cwd, setCwd] = useState('');

  useEffect(() => {
    if (!claudeDialog) return;
    setOptions({ ...loadClaudeOptions(), name: '' });
    setCwd(claudeDialog.cwd ?? '');
  }, [claudeDialog]);

  const field = (key: keyof ClaudeOptions) => ({
    label: t(`claude.${key}`),
    value: options[key],
    size: 'small' as const,
    fullWidth: true,
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => setOptions((current) => ({ ...current, [key]: e.target.value })),
  });

  const choices = (key: 'effort' | 'permissionMode', values: readonly string[]) => (
    <TextField {...field(key)} select SelectProps={{ displayEmpty: true }} InputLabelProps={{ shrink: true }}>
      <MenuItem value="">{t('claude.default')}</MenuItem>
      {values.map((value) => <MenuItem key={value} value={value}>{value}</MenuItem>)}
    </TextField>
  );

  const launch = (event: React.FormEvent) => {
    event.preventDefault();
    saveClaudeOptions(options);
    terminalStore.openClaude(cwd.trim() || undefined, options);
  };

  return (
    <Dialog open={Boolean(claudeDialog)} onClose={() => terminalStore.closeClaudeDialog()} maxWidth="sm" fullWidth>
      <form onSubmit={launch}>
        <DialogTitle>{t('claude.title')}</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ pt: 1 }}>
            <TextField label={t('claude.cwd')} value={cwd} onChange={(e) => setCwd(e.target.value)} size="small" fullWidth />
            <TextField {...field('name')} />
            <Autocomplete
              freeSolo
              options={[...MODELS]}
              inputValue={options.model}
              onInputChange={(_, model) => setOptions((current) => ({ ...current, model }))}
              renderInput={(params) => <TextField {...params} size="small" label={t('claude.model')} placeholder={t('claude.default')} />}
            />
            <Stack direction="row" spacing={2}>
              {choices('effort', EFFORTS)}
              {choices('permissionMode', PERMISSION_MODES)}
            </Stack>
            <TextField {...field('addDirs')} multiline minRows={2} />
            <TextField {...field('systemPrompt')} multiline minRows={2} />
            <TextField {...field('extraArgs')} placeholder="--chrome" />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => terminalStore.closeClaudeDialog()}>{t('claude.cancel')}</Button>
          <Button type="submit" variant="contained">{t('claude.launch')}</Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

export default ClaudeLaunchDialog;
