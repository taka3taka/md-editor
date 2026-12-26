import React, { useEffect, useState } from 'react';
import { Alert, Autocomplete, Button, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, FormHelperText, IconButton, MenuItem, Stack, TextField } from '@mui/material';
import { Close } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import {
  EFFORTS, MODELS, PERMISSION_MODES, claudeOptionsOf, deleteProject, loadClaudeOptions, loadProjects, needsRestart, saveClaudeOptions, terminalStore, useTerminalState,
  type ClaudeOptions, type SavedSession, type TerminalTab,
} from '../utils/terminalStore';

type Toggle = 'addDirsMemory' | 'remoteControl';

/** Settings of a new Claude Code terminal, with the last ones used filled in, or of an open one. */
const ClaudeLaunchDialog: React.FC = () => {
  const { t, i18n } = useTranslation();
  const { claudeDialog } = useTerminalState();
  const [options, setOptions] = useState<ClaudeOptions>(loadClaudeOptions);
  const [cwd, setCwd] = useState('');
  const [editing, setEditing] = useState<TerminalTab>();
  const [projects, setProjects] = useState<string[]>([]);
  const [sessions, setSessions] = useState<SavedSession[]>();
  const [session, setSession] = useState<SavedSession | null>(null);

  useEffect(() => {
    if (!claudeDialog) return;
    const { tab } = claudeDialog;
    setEditing(tab);
    setOptions(tab ? claudeOptionsOf(tab) : { ...loadClaudeOptions(), name: '' });
    setCwd(claudeDialog.cwd ?? '');
    setProjects(loadProjects());
  }, [claudeDialog]);

  const folder = cwd.trim();
  useEffect(() => {
    setSessions(undefined);
    setSession(null);
    if (!claudeDialog || claudeDialog.tab) return;
    let current = true;
    // Not for every letter of a folder being typed
    const timer = setTimeout(() => {
      const open = terminalStore.get().tabs.flatMap((tab) => (tab.claude ? [tab.claude] : []));
      invoke<SavedSession[]>('claude_sessions', { cwd: folder || null, open })
        .then((found) => { if (current) setSessions(found); })
        .catch(() => { if (current) setSessions([]); });
    }, 200);
    return () => { current = false; clearTimeout(timer); };
  }, [claudeDialog, folder]);

  const field = (key: Exclude<keyof ClaudeOptions, Toggle>) => ({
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

  const toggle = (key: Toggle, disabled = false) => (
    <div>
      <FormControlLabel
        disabled={disabled}
        control={
          <Checkbox
            size="small"
            checked={options[key]}
            onChange={(e) => setOptions((current) => ({ ...current, [key]: e.target.checked }))}
          />
        }
        label={t(`claude.${key}`)}
      />
      <FormHelperText disabled={disabled} sx={{ mt: 0, ml: 2.625 }}>{t(`claude.${key}Help`)}</FormHelperText>
    </div>
  );

  const restart = Boolean(editing && needsRestart(editing, options));

  const launch = (event: React.FormEvent) => {
    event.preventDefault();
    const chosen = { ...options, project: options.project.trim() };
    if (editing) {
      terminalStore.updateClaude(editing.key, chosen);
      return;
    }
    saveClaudeOptions(chosen);
    terminalStore.openClaude(folder || undefined, chosen, session?.id);
  };

  return (
    <Dialog open={Boolean(claudeDialog)} onClose={() => terminalStore.closeClaudeDialog()} maxWidth="sm" fullWidth>
      <form onSubmit={launch}>
        <DialogTitle>{t(editing ? 'claude.edit' : 'claude.title')}</DialogTitle>
        <DialogContent>
          <Stack spacing={1.5} sx={{ pt: 1 }}>
            <TextField
              label={t('claude.cwd')}
              value={cwd}
              onChange={(e) => setCwd(e.target.value)}
              size="small"
              fullWidth
              disabled={Boolean(editing)}
              helperText={editing && t('claude.cwdFixed')}
            />
            {!editing && (
              <Autocomplete
                options={sessions ?? []}
                loading={!sessions}
                loadingText="…"
                value={session}
                onChange={(_, chosen) => setSession(chosen)}
                getOptionLabel={(option) => option.title}
                getOptionKey={(option) => option.id}
                isOptionEqualToValue={(option, value) => option.id === value.id}
                noOptionsText={t('claude.noSessions')}
                renderOption={({ key, ...props }, option) => (
                  <li key={key} {...props}>
                    <span style={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{option.title}</span>
                    <span style={{ marginLeft: 12, opacity: 0.6, whiteSpace: 'nowrap' }}>
                      {new Date(option.modified).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' })}
                    </span>
                  </li>
                )}
                renderInput={(params) => (
                  <TextField {...params} size="small" label={t('claude.session')} placeholder={t('claude.newSession')} InputLabelProps={{ ...params.InputLabelProps, shrink: true }} />
                )}
              />
            )}
            <TextField {...field('name')} />
            <Autocomplete
              freeSolo
              options={projects}
              inputValue={options.project}
              onInputChange={(_, project) => setOptions((current) => ({ ...current, project }))}
              renderOption={({ key, ...props }, project) => (
                <li key={key} {...props}>
                  <span style={{ flex: 1 }}>{project}</span>
                  <IconButton
                    size="small"
                    aria-label={t('claude.deleteProject')}
                    title={t('claude.deleteProject')}
                    onClick={(e) => { e.stopPropagation(); deleteProject(project); setProjects(loadProjects()); }}
                  >
                    <Close sx={{ fontSize: 14 }} />
                  </IconButton>
                </li>
              )}
              renderInput={(params) => <TextField {...params} size="small" label={t('claude.project')} helperText={t('claude.projectHelp')} />}
            />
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
            {toggle('addDirsMemory', !options.addDirs.trim())}
            <TextField {...field('systemPrompt')} multiline minRows={2} />
            <TextField {...field('extraArgs')} placeholder="--chrome" />
            {toggle('remoteControl')}
            {restart && <Alert severity="warning" sx={{ py: 0, fontSize: '0.75rem' }}>{t('claude.restartNote')}</Alert>}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => terminalStore.closeClaudeDialog()}>{t('claude.cancel')}</Button>
          <Button type="submit" variant="contained">{t(!editing ? (session ? 'claude.resume' : 'claude.launch') : restart ? 'claude.saveRestart' : 'claude.save')}</Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

export default ClaudeLaunchDialog;
