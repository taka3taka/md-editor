import React, { useEffect, useState } from 'react';
import { Alert, Box, Button, Collapse, Dialog, DialogActions, DialogContent, DialogTitle, IconButton, Link, Snackbar, Stack, TextField, ToggleButton, ToggleButtonGroup, Tooltip } from '@mui/material';
import { AutoFixHigh, ExpandLess, ExpandMore, InsertDriveFileOutlined, Language } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { onBotsChanged } from '../api/botApi';
import { createFolder, listMade, loadCreateSettings, openMade, type CreateSettings, type Made } from '../api/createApi';
import { hasBots } from '../utils/botStore';
import { folderNameOf, MAKE_KINDS, promptOf, titleOf, type MakeKind } from '../utils/createRequest';
import { loadAgentOptions, terminalStore } from '../utils/terminalStore';

const SEEN_KEY = 'mdviewer.madeSeen';
const SHOWN = 5;

const CreateDialog: React.FC<{ onClose: () => void }> = ({ onClose }) => {
  const { t, i18n } = useTranslation();
  const [request, setRequest] = useState('');
  const [kind, setKind] = useState<MakeKind>('auto');
  const [settings, setSettings] = useState<CreateSettings>();
  const [made, setMade] = useState<Made[]>([]);
  const [more, setMore] = useState(false);
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState('');
  const fail = (error: unknown) => setProblem(String(error));

  useEffect(() => {
    loadCreateSettings().then(setSettings).catch(fail);
    listMade().then(setMade).catch(fail);
  }, []);

  const start = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!settings || !request.trim() || starting) return;
    setStarting(true);
    try {
      const cwd = await createFolder(settings, folderNameOf(request));
      // As the last Claude Code was started, apart from what belongs to that one
      const options = { ...loadAgentOptions('claude'), name: titleOf(request), project: '', addDirs: settings.addDirs, addDirsMemory: false, systemPrompt: '', extraArgs: '' };
      terminalStore.openAgent('claude', cwd, options, undefined, promptOf(kind, request, settings.rules));
      onClose();
    } catch (error) {
      fail(error);
      setStarting(false);
    }
  };

  const field = (key: keyof CreateSettings, lines?: number) => (
    <TextField
      label={t(`create.${key}`)}
      value={settings?.[key] ?? ''}
      disabled={!settings}
      onChange={(e) => setSettings((current) => current && { ...current, [key]: e.target.value })}
      size="small"
      fullWidth
      multiline={lines !== undefined}
      minRows={lines}
    />
  );

  return (
    <Dialog open onClose={onClose} maxWidth="sm" fullWidth>
      <form onSubmit={(event) => void start(event)}>
        <DialogTitle>{t('create.title')}</DialogTitle>
        <DialogContent>
          <Stack spacing={1.5} sx={{ pt: 1 }}>
            <TextField
              label={t('create.what')}
              placeholder={t('create.example')}
              value={request}
              onChange={(e) => setRequest(e.target.value)}
              InputLabelProps={{ shrink: true }}
              autoFocus
              fullWidth
              multiline
              minRows={4}
              maxRows={12}
            />
            <ToggleButtonGroup exclusive size="small" value={kind} onChange={(_, chosen: MakeKind | null) => { if (chosen) setKind(chosen); }} aria-label={t('create.kind')}>
              {MAKE_KINDS.map((one) => <ToggleButton key={one} value={one} sx={{ px: 1.5, py: 0.5, textTransform: 'none' }}>{t(`create.${one}`)}</ToggleButton>)}
            </ToggleButtonGroup>
            <Box>
              <Button size="small" color="inherit" aria-expanded={more} onClick={() => setMore(!more)} endIcon={more ? <ExpandLess /> : <ExpandMore />}>{t('create.settings')}</Button>
              <Collapse in={more} unmountOnExit>
                <Stack spacing={1.5} sx={{ pt: 1 }}>
                  {field('folder')}
                  {field('addDirs', 1)}
                  {field('rules', 3)}
                </Stack>
              </Collapse>
            </Box>
            {made.length > 0 && (
              <Box>
                <Box sx={{ fontSize: '0.75rem', color: 'text.secondary', mb: 0.5 }}>{t('create.made')}</Box>
                {made.slice(0, SHOWN).map((one) => (
                  <Box key={one.id} sx={{ display: 'flex', alignItems: 'center', gap: 1, py: 0.25, fontSize: '0.8125rem' }}>
                    {one.url ? <Language sx={{ fontSize: 16 }} /> : <InsertDriveFileOutlined sx={{ fontSize: 16 }} />}
                    <Link component="button" type="button" title={one.url || one.path} onClick={() => { openMade(one.id).then(onClose, fail); }} sx={{ flex: 1, minWidth: 0, textAlign: 'left', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{one.title}</Link>
                    <Box sx={{ color: 'text.secondary', fontSize: '0.75rem' }}>{new Date(one.at * 1000).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' })}</Box>
                  </Box>
                ))}
              </Box>
            )}
            {problem && <Alert severity="error" sx={{ py: 0, fontSize: '0.75rem' }}>{problem}</Alert>}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={onClose}>{t('create.cancel')}</Button>
          <Button type="submit" variant="contained" disabled={!settings || !request.trim() || starting}>{t('create.start')}</Button>
        </DialogActions>
      </form>
    </Dialog>
  );
};

/** Asks an agent to make a site or a file, in a new terminal. */
const CreateButton: React.FC<{ size?: 'small' | 'medium' }> = ({ size = 'medium' }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  if (!hasBots()) return null;
  return (
    <>
      <Tooltip title={t('create.title')}>
        <IconButton size={size} color="inherit" aria-label={t('create.title')} onClick={() => setOpen(true)}>
          <AutoFixHigh sx={{ fontSize: size === 'small' ? 18 : 24 }} />
        </IconButton>
      </Tooltip>
      {open && <CreateDialog onClose={() => setOpen(false)} />}
    </>
  );
};

/** Tells when something is made. */
export const MadeNotice: React.FC = () => {
  const { t } = useTranslation();
  const [news, setNews] = useState<Made>();
  useEffect(() => {
    if (!hasBots()) return;
    const look = async () => {
      const [newest] = await listMade();
      if (!newest || newest.id <= Number(localStorage.getItem(SEEN_KEY))) return;
      localStorage.setItem(SEEN_KEY, String(newest.id));
      setNews(newest);
    };
    const listening = onBotsChanged(() => { void look().catch(() => {}); });
    return () => { void listening.then((stop) => stop(), () => {}); };
  }, []);
  const close = () => setNews(undefined);
  return (
    <Snackbar
      open={Boolean(news)}
      onClose={(_, reason) => { if (reason !== 'clickaway') close(); }}
      message={news && t('create.done', { title: news.title })}
      action={(
        <>
          <Button size="small" color="inherit" onClick={() => { if (news) void openMade(news.id).catch(() => {}); close(); }}>{t('create.open')}</Button>
          <Button size="small" color="inherit" onClick={close}>{t('create.close')}</Button>
        </>
      )}
    />
  );
};

export default CreateButton;
