import React, { useEffect, useState } from 'react';
import { Alert, Autocomplete, Button, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, FormHelperText, IconButton, MenuItem, Stack, TextField } from '@mui/material';
import { Close } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import {
  agentOptionsOf, deleteProject, loadAgentOptions, loadProjects, needsRestart, saveAgentOptions, terminalStore, useTerminalState,
  type AgentOptions, type SavedSession, type TerminalTab,
} from '../utils/terminalStore';
import { AGENTS, type AgentKind } from '../utils/agents';

const ONE_LINE: React.CSSProperties = { display: 'block', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' };

type Toggle = 'addDirsMemory' | 'remoteControl';

/** Settings of a new agent terminal, with the last ones used filled in, or of an open one. */
const AgentLaunchDialog: React.FC = () => {
  const { t, i18n } = useTranslation();
  const { agentDialog } = useTerminalState();
  const [options, setOptions] = useState<AgentOptions>(() => loadAgentOptions());
  const [kind, setKind] = useState<AgentKind>('claude');
  const agent = AGENTS[kind];
  const [cwd, setCwd] = useState('');
  const [editing, setEditing] = useState<TerminalTab>();
  const [projects, setProjects] = useState<string[]>([]);
  const [sessions, setSessions] = useState<SavedSession[]>();
  const [session, setSession] = useState<SavedSession | null>(null);
  /** What is typed to find a conversation. */
  const [search, setSearch] = useState('');

  useEffect(() => {
    if (!agentDialog) return;
    const { tab } = agentDialog;
    setKind(agentDialog.kind);
    setEditing(tab);
    setOptions(tab ? agentOptionsOf(tab) : { ...loadAgentOptions(agentDialog.kind), name: '' });
    setCwd(agentDialog.cwd ?? '');
    setProjects(loadProjects());
  }, [agentDialog]);

  const folder = cwd.trim();
  useEffect(() => {
    setSession(null);
    setSearch('');
  }, [agentDialog, folder]);

  const words = search.trim();
  useEffect(() => {
    setSessions(undefined);
    if (!agentDialog || agentDialog.tab) return;
    let current = true;
    // Not for every letter that is typed
    const timer = setTimeout(() => {
      const open = terminalStore.get().tabs.flatMap((tab) => (tab.agent ? [tab.agent] : []));
      invoke<SavedSession[]>('agent_sessions', { kind: agentDialog.kind, cwd: folder || null, open, search: words || null })
        .then((found) => { if (current) setSessions(found); })
        .catch(() => { if (current) setSessions([]); });
    }, words ? 350 : 200);
    return () => { current = false; clearTimeout(timer); };
  }, [agentDialog, folder, words]);

  const field = (key: Exclude<keyof AgentOptions, Toggle>) => ({
    label: t(`claude.${key}`),
    value: options[key],
    size: 'small' as const,
    fullWidth: true,
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => setOptions((current) => ({ ...current, [key]: e.target.value })),
  });

  const choices = (key: 'effort' | 'permissionMode', values: readonly string[]) => (
    <TextField {...field(key)} select SelectProps={{ displayEmpty: true }} InputLabelProps={{ shrink: true }}>
      <MenuItem value="">{t('claude.default', { name: agent.name })}</MenuItem>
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
      terminalStore.updateAgent(editing.key, chosen);
      return;
    }
    saveAgentOptions(kind, chosen);
    terminalStore.openAgent(kind, folder || undefined, chosen, session?.id);
  };

  return (
    <Dialog open={Boolean(agentDialog)} onClose={() => terminalStore.closeAgentDialog()} maxWidth="sm" fullWidth>
      <form onSubmit={launch}>
        <DialogTitle>{t(editing ? 'claude.edit' : 'claude.title', { name: agent.name })}</DialogTitle>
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
                loadingText={words ? t('claude.searching') : '…'}
                value={session}
                onChange={(_, chosen) => setSession(chosen)}
                // Choosing one puts its title into the field, which is nothing to search for
                onInputChange={(_, text, reason) => setSearch(reason === 'input' ? text : '')}
                // Found by what was said, or by the id
                filterOptions={(found) => found}
                getOptionLabel={(option) => option.title}
                getOptionKey={(option) => option.id}
                isOptionEqualToValue={(option, value) => option.id === value.id}
                noOptionsText={t(words ? 'claude.notFound' : 'claude.noSessions')}
                renderOption={({ key, ...props }, option) => (
                  <li key={key} {...props} title={`${option.title}\n${option.id}`}>
                    <span style={{ flex: 1, minWidth: 0 }}>
                      <span style={ONE_LINE}>{option.title}</span>
                      {option.excerpt && <span style={{ ...ONE_LINE, fontSize: '0.75rem', opacity: 0.7 }}>{option.excerpt}</span>}
                    </span>
                    <span style={{ marginLeft: 12, opacity: 0.6, whiteSpace: 'nowrap', textAlign: 'right', fontSize: '0.75rem' }}>
                      <span style={{ display: 'block' }}>{new Date(option.modified).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' })}</span>
                      <span style={{ display: 'block', fontFamily: 'monospace' }}>{option.id.slice(0, 8)}</span>
                    </span>
                  </li>
                )}
                renderInput={(params) => (
                  <TextField {...params} size="small" label={t('claude.session')} placeholder={t('claude.newSession')} helperText={t(kind === 'gemini' ? 'claude.searchHelpTitles' : 'claude.searchHelp')} InputLabelProps={{ ...params.InputLabelProps, shrink: true }} />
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
              options={[...agent.models]}
              inputValue={options.model}
              onInputChange={(_, model) => setOptions((current) => ({ ...current, model }))}
              renderInput={(params) => <TextField {...params} size="small" label={t('claude.model')} placeholder={t('claude.default', { name: agent.name })} />}
            />
            <Stack direction="row" spacing={2}>
              {choices('effort', agent.efforts)}
              {choices('permissionMode', agent.permissionModes)}
            </Stack>
            <TextField {...field('addDirs')} multiline minRows={2} />
            {agent.extras && toggle('addDirsMemory', !options.addDirs.trim())}
            {agent.extras && <TextField {...field('systemPrompt')} multiline minRows={2} />}
            <TextField {...field('extraArgs')} placeholder={agent.argsExample} />
            {agent.extras && toggle('remoteControl')}
            {restart && <Alert severity="warning" sx={{ py: 0, fontSize: '0.75rem' }}>{t('claude.restartNote')}</Alert>}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => terminalStore.closeAgentDialog()}>{t('claude.cancel')}</Button>
          <Button type="submit" variant="contained">{t(!editing ? (session ? 'claude.resume' : 'claude.launch') : restart ? 'claude.saveRestart' : 'claude.save')}</Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

export default AgentLaunchDialog;
