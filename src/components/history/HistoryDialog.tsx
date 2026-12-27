import React, { useEffect, useState } from 'react';
import {
  Alert, Box, Checkbox, Chip, CircularProgress, Dialog, FormControlLabel, IconButton, InputAdornment, List, ListItemButton, MenuItem, Tab, Tabs, TextField, Tooltip, Typography, Button,
} from '@mui/material';
import { ArrowBack, Close, FolderOutlined, History, Search } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { AGENTS, AGENT_KINDS, type AgentKind } from '../../utils/agents';
import { folderName, historyApi, type HistoryProject, type HistorySession } from '../../utils/history';
import { botStore } from '../../utils/botStore';
import { terminalStore, useTerminalState } from '../../utils/terminalStore';
import { useOverlayTitleBar } from '../../hooks/useOverlayTitleBar';
import { HEADER_HEIGHT_PX, WINDOW_BUTTONS_PX } from '../../constants/layout';
import { AgentIcon } from '../AgentMenu';
import SessionReader from './SessionReader';

const SORTS = ['modified', 'name', 'count'] as const;
type Sort = (typeof SORTS)[number];
/** Rows shown at first, and with every press of the button. */
const ROWS = 200;

/** Loads again whenever `key` changes, and drops what comes too late. */
const useLoaded = <T,>(key: string | null, load: () => Promise<T>, delay = 0) => {
  const [result, setResult] = useState<{ key: string; value?: T; failed?: boolean }>();
  useEffect(() => {
    if (key === null) return;
    let current = true;
    const timer = setTimeout(() => {
      load().then((value) => { if (current) setResult({ key, value }); }).catch(() => { if (current) setResult({ key, failed: true }); });
    }, delay);
    return () => { current = false; clearTimeout(timer); };
    // `key` stands for everything `load` depends on
  }, [key, delay]);
  return key !== null && result?.key === key ? result : undefined;
};

const ELLIPSIS: React.CSSProperties = { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' };

const Waiting: React.FC<{ failed?: boolean }> = ({ failed }) => {
  const { t } = useTranslation();
  return failed
    ? <Alert severity="error" sx={{ m: 2 }}>{t('history.failed')}</Alert>
    : <Box sx={{ textAlign: 'center', p: 4 }}><CircularProgress size={22} aria-label={t('history.loading')} /></Box>;
};

/** A list that grows with a button, as there can be thousands. */
const Rows = <T,>({ items, empty, children }: { items: T[]; empty: string; children: (item: T) => React.ReactNode }) => {
  const { t } = useTranslation();
  const [count, setCount] = useState(ROWS);
  if (items.length === 0) return <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>{empty}</Typography>;
  return (
    <List dense disablePadding>
      {items.slice(0, count).map(children)}
      {items.length > count && <Button fullWidth size="small" onClick={() => setCount(count + ROWS)}>{t('history.moreRows', { count: items.length - count })}</Button>}
    </List>
  );
};

const SessionRow: React.FC<{ session: HistorySession; selected?: boolean; withFolder?: boolean; onClick: () => void }> = ({ session, selected, withFolder, onClick }) => {
  const { t, i18n } = useTranslation();
  return (
    <ListItemButton divider selected={selected} onClick={onClick} title={`${session.title}\n${session.id}`} sx={{ display: 'block', py: 0.75 }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75, fontSize: '0.8125rem' }}>
        {withFolder && <AgentIcon kind={session.kind} size={14} title={AGENTS[session.kind].name} />}
        <span style={ELLIPSIS}>{session.title}</span>
        {session.automatic && <Chip size="small" label={t('history.automatic')} sx={{ height: 16, borderRadius: '3px', fontSize: '0.625rem' }} />}
      </Box>
      {session.excerpt && <Box sx={{ ...ELLIPSIS, fontSize: '0.75rem', color: 'text.primary', opacity: 0.8 }}>{session.excerpt}</Box>}
      <Box sx={{ display: 'flex', gap: 1, fontSize: '0.6875rem', color: 'text.secondary' }}>
        <span style={{ whiteSpace: 'nowrap' }}>{new Date(session.modified).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' })}</span>
        <span style={{ fontFamily: 'monospace' }}>{session.id.slice(0, 8)}</span>
        {withFolder && <span style={ELLIPSIS}>{session.cwd}</span>}
      </Box>
    </ListItemButton>
  );
};

const SearchField: React.FC<{ label: string; value: string; onChange: (value: string) => void; autoFocus?: boolean }> = ({ label, value, onChange, autoFocus }) => (
  <TextField
    size="small" fullWidth placeholder={label} value={value} autoFocus={autoFocus} onChange={(e) => onChange(e.target.value)}
    inputProps={{ 'aria-label': label }}
    InputProps={{ startAdornment: <InputAdornment position="start"><Search sx={{ fontSize: 18 }} /></InputAdornment> }}
  />
);

/** The conversations of one folder, and the one that was chosen. */
const ProjectView: React.FC<{ kind: AgentKind; cwd: string; automatic: boolean; start: HistorySession | null; startWords: string }> = ({ kind, cwd, automatic, start, startWords }) => {
  const { t } = useTranslation();
  const [chosen, setChosen] = useState<HistorySession | null>(start);
  const [words, setWords] = useState('');
  /** What `chosen` was found by. */
  const [foundBy, setFoundBy] = useState(startWords);
  const query = words.trim();
  const all = useLoaded(JSON.stringify([kind, cwd]), () => historyApi.sessions(kind, cwd));
  const found = useLoaded(query ? JSON.stringify([kind, cwd, query, automatic]) : null, () => historyApi.search([kind], cwd, query, automatic), 350);
  const list = query ? found : all;
  const sessions = query ? found?.value : all?.value?.sessions.filter((session) => automatic || !session.automatic || session.id === start?.id);
  const newest = sessions?.[0];
  useEffect(() => {
    if (!chosen && !query && newest) setChosen(newest);
  }, [chosen, query, newest]);

  return (
    <Box sx={{ flex: 1, minHeight: 0, display: 'flex' }}>
      <Box sx={{ width: 320, flexShrink: 0, borderRight: 1, borderColor: 'divider', display: 'flex', flexDirection: 'column' }}>
        <Box sx={{ p: 1 }}><SearchField label={t('history.searchFolder')} value={words} onChange={setWords} /></Box>
        <Box sx={{ flex: 1, overflow: 'auto' }}>
          {!sessions ? <Waiting failed={list?.failed} /> : (
            <Rows key={query} items={sessions} empty={t(query ? 'history.notFound' : 'history.noSessions')}>
              {(session) => (
                <SessionRow key={session.id} session={session} selected={session.id === chosen?.id} onClick={() => { setChosen(session); setFoundBy(query); }} />
              )}
            </Rows>
          )}
        </Box>
      </Box>
      {chosen
        ? <SessionReader key={`${chosen.id}-${chosen.at}-${foundBy}`} session={chosen} words={foundBy} canResume={all?.value?.exists ?? false} onResume={(session) => { void botStore.resume(session.kind, session.cwd, session.id); }} />
        : <Box sx={{ flex: 1 }} />}
    </Box>
  );
};

const HistoryView: React.FC = () => {
  const { t, i18n } = useTranslation();
  const overlayTitleBar = useOverlayTitleBar();
  const [kind, setKind] = useState<AgentKind>('claude');
  const [everyAgent, setEveryAgent] = useState(false);
  const [automatic, setAutomatic] = useState(false);
  const [words, setWords] = useState('');
  const [filter, setFilter] = useState('');
  const [sort, setSort] = useState<Sort>('modified');
  const [opened, setOpened] = useState<{ kind: AgentKind; cwd: string; session: HistorySession | null } | null>(null);

  const query = words.trim();
  const kinds = everyAgent ? [...AGENT_KINDS] : [kind];
  const projects = useLoaded(kind, () => historyApi.projects(kind));
  const found = useLoaded(query ? JSON.stringify([kinds, query, automatic]) : null, () => historyApi.search(kinds, null, query, automatic), 350);
  const count = (project: HistoryProject) => project.held + (automatic ? project.automatic : 0);
  const listed = projects?.value
    ?.filter((project) => count(project) > 0 && project.cwd.toLowerCase().includes(filter.trim().toLowerCase()))
    .sort((a, b) => (sort === 'name' ? folderName(a.cwd).localeCompare(folderName(b.cwd)) : sort === 'count' ? count(b) - count(a) : b.modified - a.modified));

  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
      {/* It covers the header of the app, so it takes over as the title bar on macOS */}
      <Box
        data-tauri-drag-region="deep"
        sx={{
          display: 'flex', alignItems: 'center', gap: 1, pl: overlayTitleBar ? `${WINDOW_BUTTONS_PX}px` : 1.5, pr: 1.5, flexShrink: 0,
          height: HEADER_HEIGHT_PX, boxSizing: 'border-box', borderBottom: 1, borderColor: 'divider', bgcolor: 'background.paper',
        }}
      >
        {opened
          ? <Tooltip title={t('history.back')}><IconButton size="small" aria-label={t('history.back')} onClick={() => setOpened(null)}><ArrowBack sx={{ fontSize: 18 }} /></IconButton></Tooltip>
          : <History color="primary" sx={{ fontSize: 18 }} />}
        <Typography variant="subtitle1" component="h2" noWrap>{opened ? folderName(opened.cwd) || t('history.withoutFolder') : t('history.title')}</Typography>
        {opened && <><AgentIcon kind={opened.kind} size={14} title={AGENTS[opened.kind].name} /><Typography variant="caption" color="text.secondary" noWrap>{opened.cwd}</Typography></>}
        <Box sx={{ flex: 1 }} />
        <FormControlLabel
          sx={{ mr: 1, whiteSpace: 'nowrap' }}
          control={<Checkbox size="small" checked={automatic} onChange={(e) => setAutomatic(e.target.checked)} sx={{ p: 0.5 }} />}
          label={<Tooltip title={t('history.automaticHelp')}><Typography variant="caption">{t('history.showAutomatic')}</Typography></Tooltip>}
        />
        <IconButton size="small" aria-label={t('buttons.close')} onClick={() => terminalStore.setHistory(false)}><Close sx={{ fontSize: 18 }} /></IconButton>
      </Box>

      {opened && <ProjectView key={`${opened.kind} ${opened.cwd}`} kind={opened.kind} cwd={opened.cwd} automatic={automatic} start={opened.session} startWords={query} />}
      {!opened && (
        <Box sx={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column', width: '100%', maxWidth: 1000, mx: 'auto' }}>
          <Tabs value={kind} onChange={(_, chosen: AgentKind) => setKind(chosen)} sx={{ minHeight: 40, px: 2 }}>
            {AGENT_KINDS.map((one) => (
              <Tab key={one} value={one} icon={<AgentIcon kind={one} size={16} />} iconPosition="start" label={one === 'gemini' ? 'Gemini (Agy)' : AGENTS[one].name} sx={{ minHeight: 40, textTransform: 'none', gap: 0.75 }} />
            ))}
          </Tabs>
          <Box sx={{ px: 2, pt: 1.5, pb: 1, display: 'flex', alignItems: 'center', gap: 1 }}>
            <SearchField label={t('history.searchAll')} value={words} onChange={setWords} autoFocus />
            <TextField select size="small" value={everyAgent ? 'all' : 'one'} onChange={(e) => setEveryAgent(e.target.value === 'all')} inputProps={{ 'aria-label': t('history.scope') }} sx={{ minWidth: 190 }}>
              <MenuItem value="one">{t('history.onlyAgent', { name: AGENTS[kind].name })}</MenuItem>
              <MenuItem value="all">{t('history.everyAgent')}</MenuItem>
            </TextField>
          </Box>
          {!query && (
            <Box sx={{ px: 2, pb: 1, display: 'flex', gap: 1 }}>
              <TextField size="small" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t('history.filter')} inputProps={{ 'aria-label': t('history.filter') }} sx={{ flex: 1 }} />
              <TextField select size="small" value={sort} onChange={(e) => setSort(e.target.value as Sort)} inputProps={{ 'aria-label': t('history.sort') }} sx={{ minWidth: 190 }}>
                {SORTS.map((one) => <MenuItem key={one} value={one}>{t(`history.sortBy.${one}`)}</MenuItem>)}
              </TextField>
            </Box>
          )}
          <Box sx={{ flex: 1, overflow: 'auto', mx: 2, borderTop: 1, borderColor: 'divider' }}>
            {query && (!found?.value ? <Waiting failed={found?.failed} /> : (
              <>
                {found.value.length >= 100 && <Typography variant="caption" color="text.secondary" sx={{ p: 1, display: 'block' }}>{t('history.tooMany')}</Typography>}
                <Rows key={query} items={found.value} empty={t('history.notFound')}>
                  {(session) => <SessionRow key={`${session.kind}-${session.id}`} session={session} withFolder onClick={() => setOpened({ kind: session.kind, cwd: session.cwd, session })} />}
                </Rows>
              </>
            ))}
            {!query && (!listed ? <Waiting failed={projects?.failed} /> : (
              <Rows key={kind} items={listed} empty={t('history.noProjects')}>
                {(project) => (
                  <ListItemButton key={project.cwd} divider onClick={() => setOpened({ kind, cwd: project.cwd, session: null })} sx={{ gap: 1.5, py: 1 }}>
                    <FolderOutlined sx={{ fontSize: 20, color: AGENTS[kind].color }} />
                    <Box sx={{ flex: 1, minWidth: 0 }}>
                      <Box sx={{ ...ELLIPSIS, fontSize: '0.875rem' }}>{folderName(project.cwd) || t('history.withoutFolder')}</Box>
                      <Box sx={{ ...ELLIPSIS, fontSize: '0.75rem', color: 'text.secondary' }}>{project.cwd}</Box>
                    </Box>
                    <Box sx={{ textAlign: 'right', fontSize: '0.75rem', color: 'text.secondary', whiteSpace: 'nowrap' }}>
                      <div>{t('history.count', { count: count(project) })}</div>
                      <div>{new Date(project.modified).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' })}</div>
                    </Box>
                  </ListItemButton>
                )}
              </Rows>
            ))}
          </Box>
        </Box>
      )}
    </Box>
  );
};

/** Looks through the saved conversations of all agents. Nothing in them is changed. */
const HistoryDialog: React.FC = () => {
  const { history } = useTerminalState();
  return (
    <Dialog fullScreen open={history} onClose={() => terminalStore.setHistory(false)} PaperProps={{ sx: { bgcolor: 'background.default' } }}>
      <HistoryView />
    </Dialog>
  );
};

export default HistoryDialog;
