import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Alert, Box, Button, Chip, CircularProgress, IconButton, InputBase, Tooltip, Typography } from '@mui/material';
import { ContentCopy, ExpandMore, KeyboardArrowDown, KeyboardArrowUp, PlayArrow, Search, VerticalAlignBottom, VerticalAlignTop } from '@mui/icons-material';
import { alpha } from '@mui/material/styles';
import { useTranslation } from 'react-i18next';
import { openUrl } from '@tauri-apps/plugin-opener';
import { AGENTS } from '../../utils/agents';
import { chatToHtml } from '../../utils/chatMarkdown';
import { historyApi, toBlocks, type HistoryEntry, type HistoryPage, type HistoryPlace, type HistorySession } from '../../utils/history';

const MONO = 'Menlo, Monaco, Consolas, monospace';
const MARKDOWN = {
  fontSize: '0.8125rem', lineHeight: 1.7, overflowWrap: 'anywhere',
  '& > :first-of-type': { mt: 0 }, '& > :last-child': { mb: 0 },
  '& p, & ul, & ol, & pre, & table, & blockquote': { my: 1 },
  '& h1, & h2, & h3, & h4': { fontSize: '0.9375rem', lineHeight: 1.5, mt: 2, mb: 0.75 },
  '& ul, & ol': { pl: 3 },
  '& code': { fontFamily: MONO, fontSize: '0.75rem', bgcolor: 'action.hover', px: 0.5, borderRadius: '2px' },
  '& pre': { p: 1, overflowX: 'auto', bgcolor: 'action.hover', borderRadius: '3px' },
  '& pre code': { bgcolor: 'transparent', p: 0 },
  '& table': { display: 'block', overflowX: 'auto', borderCollapse: 'collapse' },
  '& th, & td': { border: 1, borderColor: 'divider', px: 1, py: 0.5, textAlign: 'left' },
  '& blockquote': { borderLeft: 3, borderColor: 'divider', pl: 1.5, ml: 0, color: 'text.secondary' },
  '& a': { color: 'primary.main' },
} as const;

const time = (entry: HistoryEntry, language: string) => {
  const date = new Date(entry.time ?? NaN);
  return Number.isNaN(date.getTime()) ? '' : date.toLocaleString(language, { dateStyle: 'short', timeStyle: 'short' });
};

const Cut: React.FC = () => {
  const { t } = useTranslation();
  return <Typography variant="caption" color="text.secondary">{t('history.cut')}</Typography>;
};

const Said = React.memo<{ entry: HistoryEntry; agent: string; isTarget: boolean }>(({ entry, agent, isTarget }) => {
  const { t, i18n } = useTranslation();
  const isUser = entry.kind === 'user';
  const html = useMemo(() => (isUser ? '' : chatToHtml(entry.text)), [entry.text, isUser]);
  return (
    <Box
      data-at={entry.at}
      sx={(theme) => ({
        px: 1.5, py: 1, my: 1, borderRadius: '4px', borderLeft: 3,
        borderColor: isUser ? 'primary.main' : 'transparent',
        bgcolor: isUser ? alpha(theme.palette.primary.main, 0.1) : 'transparent',
        outline: isTarget ? `1px solid ${theme.palette.warning.main}` : 'none',
      })}
    >
      <Typography variant="caption" color="text.secondary" component="div" sx={{ mb: 0.5 }}>
        {isUser ? t('history.you') : agent}
        <span style={{ marginLeft: 8, opacity: 0.8 }}>{time(entry, i18n.language)}</span>
      </Typography>
      {isUser
        ? <Box sx={{ fontSize: '0.8125rem', lineHeight: 1.7, whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>{entry.text}</Box>
        : <Box sx={MARKDOWN} dangerouslySetInnerHTML={{ __html: html }} />}
      {entry.cut && <Cut />}
    </Box>
  );
});
Said.displayName = 'Said';

const Done = React.memo<{ entries: HistoryEntry[] }>(({ entries }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const names = [...new Set(entries.flatMap((entry) => (entry.kind === 'tool' && entry.name ? [entry.name] : [])))];
  return (
    <Box data-at={entries[0].at} sx={{ ml: 1.5 }}>
      <Button
        size="small" color="inherit" aria-expanded={open} onClick={() => setOpen(!open)}
        startIcon={<ExpandMore sx={{ transform: open ? 'none' : 'rotate(-90deg)' }} />}
        sx={{ color: 'text.secondary', textTransform: 'none', fontSize: '0.75rem', py: 0.25, maxWidth: '100%' }}
      >
        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
          {t('history.done', { count: entries.length })}{names.length > 0 && `: ${names.slice(0, 5).join(', ')}`}
        </span>
      </Button>
      {open && entries.map((entry, index) => (
        <Box key={index} sx={{ ml: 1.25, pl: 1.5, py: 0.5, borderLeft: 1, borderColor: 'divider' }}>
          <Typography variant="caption" color="text.secondary">{t(`history.kind.${entry.kind}`)}{entry.name && ` ${entry.name}`}</Typography>
          <Box component="pre" sx={{ m: 0, maxHeight: 320, overflow: 'auto', fontFamily: MONO, fontSize: '0.6875rem', lineHeight: 1.5, whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
            {entry.text}
          </Box>
          {entry.cut && <Cut />}
        </Box>
      ))}
    </Box>
  );
});
Done.displayName = 'Done';

interface SessionReaderProps {
  session: HistorySession;
  /** What it was found by. */
  words: string;
  /** Without its folder a conversation cannot go on. */
  canResume: boolean;
  onResume: (session: HistorySession) => void;
}

/** One conversation. Long ones are read a part at a time, from the end or from what was found. */
const SessionReader: React.FC<SessionReaderProps> = ({ session, words, canResume, onResume }) => {
  const { t } = useTranslation();
  const { kind, id } = session;
  const [page, setPage] = useState<HistoryPage>();
  const [failed, setFailed] = useState(false);
  const [loading, setLoading] = useState(false);
  const [target, setTarget] = useState<number | null>(session.at);
  const [search, setSearch] = useState(session.at === null ? '' : words);
  const [places, setPlaces] = useState<HistoryPlace[]>();
  const [copied, setCopied] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  /** Answers to older requests are dropped. */
  const request = useRef(0);
  const isLoading = useRef(false);
  /** Where to be once the page is there: at a place, at an end, or where it was before more came in above. */
  const next = useRef<{ at: number } | { end: 'top' | 'bottom' } | { height: number } | null>(null);

  const load = useCallback(async (read: () => Promise<HistoryPage>) => {
    const mine = ++request.current;
    isLoading.current = true;
    setLoading(true);
    try {
      const found = await read();
      if (request.current === mine) { setPage(found); setFailed(false); }
    } catch {
      if (request.current === mine) setFailed(true);
    } finally {
      if (request.current === mine) { isLoading.current = false; setLoading(false); }
    }
  }, []);

  const goTo = useCallback((at: number) => {
    setTarget(at);
    next.current = { at };
    void load(async () => {
      const [before, after] = await Promise.all([historyApi.page(kind, id, { before: at }), historyApi.page(kind, id, { after: at })]);
      return { entries: [...before.entries, ...after.entries], start: before.start, before: before.before, end: after.end, after: after.after };
    });
  }, [kind, id, load]);

  const goToEnd = useCallback((end: 'top' | 'bottom') => {
    setTarget(null);
    next.current = { end };
    void load(() => historyApi.page(kind, id, end === 'top' ? { after: 0 } : {}));
  }, [kind, id, load]);

  useEffect(() => {
    if (session.at === null) goToEnd('bottom');
    else goTo(session.at);
    return () => { request.current += 1; };
  }, [session.at, goTo, goToEnd]);

  const more = (where: 'before' | 'after') => {
    if (!page?.[where] || isLoading.current) return;
    void load(async () => {
      const found = await historyApi.page(kind, id, where === 'before' ? { before: page.start } : { after: page.end });
      if (where === 'after') return { ...page, entries: [...page.entries, ...found.entries], end: found.end, after: found.after };
      next.current = { height: scroller.current?.scrollHeight ?? 0 };
      return { ...page, entries: [...found.entries, ...page.entries], start: found.start, before: found.before };
    });
  };

  useLayoutEffect(() => {
    const box = scroller.current;
    const to = next.current;
    next.current = null;
    if (!box || !page || !to) return;
    if ('height' in to) box.scrollTop += box.scrollHeight - to.height;
    else if ('end' in to) box.scrollTop = to.end === 'top' ? 0 : box.scrollHeight;
    else box.querySelector(`[data-at="${to.at}"]`)?.scrollIntoView?.({ block: 'center' });
  }, [page]);

  const query = search.trim();
  useEffect(() => {
    setPlaces(undefined);
    if (!query) return;
    let current = true;
    const timer = setTimeout(() => {
      historyApi.find(kind, id, query).then((found) => { if (current) setPlaces(found); }).catch(() => { if (current) setPlaces([]); });
    }, 300);
    return () => { current = false; clearTimeout(timer); };
  }, [kind, id, query]);

  const shown = places?.findIndex((place) => place.at === target) ?? -1;
  const step = (by: 1 | -1) => {
    if (!places?.length) return;
    // The first step goes to the newest one
    const to = shown < 0 ? places.length - 1 : (shown + by + places.length) % places.length;
    goTo(places[to].at);
  };

  const copyId = () => {
    navigator.clipboard.writeText(id).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }).catch(() => {});
  };

  const openLink = (event: React.MouseEvent) => {
    const link = (event.target as HTMLElement).closest('a');
    if (!link) return;
    // The app itself must not go there
    event.preventDefault();
    const href = link.getAttribute('href') ?? '';
    if (/^(https?|mailto):/i.test(href)) openUrl(href).catch(() => {});
  };

  const blocks = useMemo(() => toBlocks(page?.entries ?? []), [page]);
  const button = (label: string, icon: React.ReactNode, onClick: () => void, disabled = false) => (
    <Tooltip title={label}><span><IconButton size="small" aria-label={label} disabled={disabled} onClick={onClick}>{icon}</IconButton></span></Tooltip>
  );
  const moreButton = (where: 'before' | 'after') => page?.[where] && (
    <Box sx={{ textAlign: 'center', py: 1 }}><Button size="small" disabled={loading} onClick={() => more(where)}>{t(`history.${where}`)}</Button></Box>
  );

  return (
    <Box sx={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column' }}>
      <Box sx={{ px: 2, py: 1, borderBottom: 1, borderColor: 'divider', display: 'flex', alignItems: 'center', gap: 1 }}>
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Typography variant="subtitle2" component="h3" noWrap title={session.title}>{session.title}</Typography>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, color: 'text.secondary' }}>
            <Typography variant="caption" noWrap sx={{ fontFamily: MONO }}>{id}</Typography>
            <Tooltip title={t(copied ? 'history.copied' : 'history.copyId')}>
              <IconButton size="small" color="inherit" aria-label={t('history.copyId')} onClick={copyId} sx={{ p: 0.25 }}><ContentCopy sx={{ fontSize: 13 }} /></IconButton>
            </Tooltip>
            {session.automatic && <Chip size="small" label={t('history.automatic')} sx={{ height: 16, borderRadius: '3px', fontSize: '0.625rem' }} />}
          </Box>
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', border: 1, borderColor: 'divider', borderRadius: '4px', pl: 1, width: 250 }}>
          <Search sx={{ fontSize: 16, color: 'text.secondary', mr: 0.5 }} />
          <InputBase
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) step(e.shiftKey ? -1 : 1); }}
            placeholder={t('history.findHere')}
            inputProps={{ 'aria-label': t('history.findHere') }}
            sx={{ flex: 1, fontSize: '0.75rem' }}
          />
          {query && <Typography variant="caption" color="text.secondary">{places ? `${shown + 1}/${places.length}` : '…'}</Typography>}
          {button(t('history.previous'), <KeyboardArrowUp sx={{ fontSize: 16 }} />, () => step(-1), !places?.length)}
          {button(t('history.next'), <KeyboardArrowDown sx={{ fontSize: 16 }} />, () => step(1), !places?.length)}
        </Box>
        {button(t('history.toTop'), <VerticalAlignTop sx={{ fontSize: 18 }} />, () => goToEnd('top'))}
        {button(t('history.toBottom'), <VerticalAlignBottom sx={{ fontSize: 18 }} />, () => goToEnd('bottom'))}
        <Tooltip title={canResume ? '' : t('history.noFolder')}>
          <span>
            <Button size="small" variant="contained" disabled={!canResume} startIcon={<PlayArrow />} onClick={() => onResume(session)} sx={{ whiteSpace: 'nowrap' }}>
              {t('history.resume')}
            </Button>
          </span>
        </Tooltip>
      </Box>
      <Box
        ref={scroller}
        onClick={openLink}
        onScroll={(e) => {
          const { scrollTop, scrollHeight, clientHeight } = e.currentTarget;
          if (scrollTop < 200) more('before');
          else if (scrollHeight - scrollTop - clientHeight < 200) more('after');
        }}
        sx={{ flex: 1, overflow: 'auto', px: 2, py: 1 }}
      >
        <Box sx={{ maxWidth: 900, mx: 'auto' }}>
          {failed && <Alert severity="error">{t('history.failed')}</Alert>}
          {!page && loading && <Box sx={{ textAlign: 'center', p: 4 }}><CircularProgress size={22} /></Box>}
          {moreButton('before')}
          {blocks.map((block, index) => ('said' in block
            ? <Said key={`${block.said.at}-${index}`} entry={block.said} agent={AGENTS[kind].name} isTarget={block.said.at === target} />
            : <Done key={`${block.done[0].at}-${index}`} entries={block.done} />))}
          {page && blocks.length === 0 && !failed && <Typography variant="body2" color="text.secondary">{t('history.nothing')}</Typography>}
          {moreButton('after')}
        </Box>
      </Box>
    </Box>
  );
};

export default SessionReader;
