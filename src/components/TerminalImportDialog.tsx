import React, { useEffect, useState } from 'react';
import { Alert, Box, Button, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { AGENTS } from '../utils/agents';
import { folderName } from '../utils/terminalGroups';
import { importTerminals, isOpen, parseTerminals, type FileTerminal, type TerminalFile } from '../utils/terminalFile';
import { terminalStore, useTerminalState } from '../utils/terminalStore';

type Row = { terminal: FileTerminal; problem?: 'open' | 'noFolder' };

// Not a network folder: Windows would sign in to the server just to look
const isFolder = (path: string) => (/^[\\/]{2}/.test(path) ? Promise.resolve(false) :
  invoke('read_directory', { path, showAllFiles: false }).then(() => true, () => false));

/** Shows what is in a file before any of it is started, as it also says how the agents are run. */
const TerminalImportDialog: React.FC = () => {
  const { t } = useTranslation();
  const { transfer } = useTerminalState();
  const [file, setFile] = useState<TerminalFile>();
  const [rows, setRows] = useState<Row[]>([]);
  const [chosen, setChosen] = useState<FileTerminal[]>([]);

  useEffect(() => {
    setFile(undefined);
    if (transfer?.content === undefined) return;
    let current = true;
    void (async () => {
      try {
        const parsed = parseTerminals(transfer.content ?? '');
        const { tabs } = terminalStore.get();
        const found = await Promise.all(parsed.terminals.map(async (terminal): Promise<Row> => ({
          terminal,
          problem: isOpen(terminal, tabs) ? 'open' : terminal.cwd && !(await isFolder(terminal.cwd)) ? 'noFolder' : undefined,
        })));
        if (!current) return;
        setRows(found);
        // What was written by hand into the settings has to be looked at first
        setChosen(found.map((row) => row.terminal).filter((terminal, i) =>
          !found[i].problem && !terminal.options.extraArgs.trim() && !terminal.options.systemPrompt.trim()));
        setFile(parsed);
      } catch {
        if (current) terminalStore.setTransfer({ error: t('terminal.importInvalid') });
      }
    })();
    return () => { current = false; };
  }, [transfer, t]);

  const close = () => terminalStore.setTransfer(null);
  const details = ({ kind, cwd, options }: FileTerminal) =>
    [AGENTS[kind].name, options.project, options.model, options.permissionMode, cwd].filter(Boolean).join(' · ');

  return (
    <Dialog open={Boolean(transfer?.error || file)} onClose={close} maxWidth="sm" fullWidth>
      <DialogTitle sx={{ fontSize: '1rem', pb: 1 }}>{t(transfer?.error ? 'terminal.transfer' : 'terminal.importTitle')}</DialogTitle>
      <DialogContent sx={{ fontSize: '0.8125rem' }}>
        {transfer?.error && <Alert severity="error">{transfer.error}</Alert>}
        {!transfer?.error && file && (
          <>
            <Box sx={{ mb: 1, opacity: 0.8 }}>{t(rows.length > 0 ? 'terminal.importHelp' : 'terminal.importEmpty')}</Box>
            {rows.map(({ terminal, problem }, index) => (
              <FormControlLabel
                key={index}
                disabled={Boolean(problem)}
                sx={{ display: 'flex', alignItems: 'flex-start', mr: 0, py: 0.5 }}
                control={(
                  <Checkbox
                    size="small"
                    sx={{ py: 0.25 }}
                    checked={chosen.includes(terminal)}
                    onChange={(e) => setChosen((now) => (e.target.checked ? [...now, terminal] : now.filter((other) => other !== terminal)))}
                  />
                )}
                label={(
                  <Box sx={{ fontSize: '0.8125rem', overflowWrap: 'anywhere' }}>
                    <Box sx={{ fontWeight: 600 }}>{terminal.options.name || folderName(terminal.cwd) || AGENTS[terminal.kind].name}</Box>
                    <Box sx={{ fontSize: '0.75rem', opacity: 0.7 }}>{details(terminal)}</Box>
                    {(['addDirs', 'extraArgs', 'systemPrompt'] as const).filter((key) => terminal.options[key].trim()).map((key) => (
                      <Box key={key} sx={{ fontSize: '0.75rem', whiteSpace: 'pre-wrap', color: key === 'addDirs' ? undefined : 'warning.main' }}>{t(`terminal.import_${key}`)}: {terminal.options[key].trim()}</Box>
                    ))}
                    {(['addDirsMemory', 'remoteControl'] as const).filter((key) => terminal.options[key]).map((key) => (
                      <Box key={key} sx={{ fontSize: '0.75rem' }}>{t(`claude.${key}`)}</Box>
                    ))}
                    {problem && <Box sx={{ fontSize: '0.75rem', color: 'warning.main' }}>{t(`terminal.import_${problem}`)}</Box>}
                  </Box>
                )}
              />
            ))}
          </>
        )}
      </DialogContent>
      <DialogActions>
        <Button size="small" onClick={close}>{t(transfer?.error ? 'buttons.close' : 'claude.cancel')}</Button>
        {!transfer?.error && file && (
          <Button size="small" variant="contained" onClick={() => { close(); importTerminals(file, rows.map((row) => row.terminal).filter((terminal) => chosen.includes(terminal))); }}>
            {chosen.length > 0 ? t('terminal.importStart', { count: chosen.length }) : t('terminal.importSettingsOnly')}
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
};

export default TerminalImportDialog;
