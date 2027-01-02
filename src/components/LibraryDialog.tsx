import React, { useEffect, useState } from 'react';
import { Alert, Box, Button, CircularProgress, Dialog, InputAdornment, Link, Tab, Tabs, TextField, Typography } from '@mui/material';
import { AutoFixHigh, Close, EditOutlined, InsertDriveFileOutlined, Language, LockOutlined, Refresh, Search } from '@mui/icons-material';
import { openUrl } from '@tauri-apps/plugin-opener';
import { useTranslation } from 'react-i18next';
import { listMade, openMade, type Made } from '../api/createApi';
import { NOT_LINKED, useLinks } from '../api/linksApi';
import { listSites, listStoredFiles, type Site, type StoredFile } from '../api/libraryApi';
import { startChanging, type Target } from '../utils/createRequest';
import LinkCard from './settings/LinkCard';
import TipButton from './TipButton';

type Shelf = 'sites' | 'files';
/** More than these are shown only when asked for. */
const PAGE = 200;

interface Item {
  key: string;
  name: string;
  /** Before the name of other things, and in a list of its own. */
  made: boolean;
  state?: string;
  hidden?: boolean;
  detail: string;
  /** In milliseconds since 1970. */
  at: number;
  open: () => Promise<void>;
  links: { label: string; url: string }[];
  /** `null` when it can not be worked on from here. */
  target: Target | null;
}

const isWeb = (url: string) => /^https?:\/\//i.test(url);
const sizeOf = (bytes: number) => (bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${Math.round(bytes / 1024)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`);

const ofSite = (site: Site, t: (key: string) => string): Item => {
  const links = site.links.filter((link) => isWeb(link.url));
  const main = links[0]?.url ?? site.page;
  return {
    key: `site ${site.slug}`,
    name: site.name,
    made: false,
    state: ['developing', 'live', 'paused', 'ended'].includes(site.status) ? t(`library.${site.status}`) : site.status,
    detail: [site.category, site.summary].filter(Boolean).join(' ・ '),
    at: Date.parse(site.lastCommitAt ?? site.updatedAt) || 0,
    open: () => openUrl(main),
    links: [...links, { label: t('library.about'), url: site.page }].filter((link) => isWeb(link.url)),
    target: site.folders.length > 0 ? { name: site.name, folders: site.folders, about: Object.fromEntries(links.map((link) => [link.label, link.url])) } : null,
  };
};

const ofFile = (file: StoredFile): Item => ({
  key: `file ${file.path}`,
  name: file.displayName,
  made: false,
  hidden: !file.isShared,
  detail: `${file.path} ・ ${sizeOf(file.sizeBytes)}`,
  at: Date.parse(file.updatedAt) || 0,
  open: () => openUrl(file.page),
  links: [],
  target: { name: file.displayName, folders: [], about: { path: file.path, page: file.page }, note: 'path は保存先でのパスです。手元にはないので、保存先から読んで直し、同じパスに保存してください。' },
});

const ofMade = (made: Made): Item => ({
  key: `made ${made.id}`,
  name: made.title,
  made: true,
  detail: made.url || made.path,
  at: made.at * 1000,
  open: () => openMade(made.id),
  links: [],
  target: made.folder ? { name: made.title, folders: [made.folder], about: { ...(made.url && { url: made.url }), ...(made.path && { path: made.path }) } } : null,
});

const Row: React.FC<{ item: Item; asking: boolean; onAsk: () => void; onStarted: () => void; onOpened: () => void }> = ({ item, asking, onAsk, onStarted, onOpened }) => {
  const { t, i18n } = useTranslation();
  const [request, setRequest] = useState('');
  const [starting, setStarting] = useState(false);
  const [problem, setProblem] = useState('');
  const fail = (error: unknown) => { setProblem(String(error)); setStarting(false); };
  const start = (event: React.FormEvent) => {
    event.preventDefault();
    if (!item.target || !request.trim() || starting) return;
    setStarting(true);
    startChanging(item.target, request).then(onStarted, fail);
  };
  const Icon = item.key.startsWith('file') || (item.made && !isWeb(item.detail)) ? InsertDriveFileOutlined : Language;
  return (
    <Box component="li" sx={{ px: 2, py: 0.75, borderBottom: 1, borderColor: 'divider', listStyle: 'none' }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
        <Icon sx={{ fontSize: 18, color: 'text.secondary' }} />
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Box sx={{ display: 'flex', alignItems: 'baseline', gap: 1, minWidth: 0 }}>
            <Link component="button" type="button" underline="hover" onClick={() => { item.open().then(item.made ? onOpened : undefined, fail); }} sx={{ fontSize: '0.875rem', textAlign: 'left', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{item.name}</Link>
            {item.state && <Box component="span" sx={{ fontSize: '0.6875rem', color: 'text.secondary', border: 1, borderColor: 'divider', borderRadius: '3px', px: 0.5, flexShrink: 0 }}>{item.state}</Box>}
            {item.hidden && <LockOutlined titleAccess={t('library.notShared')} sx={{ fontSize: 13, color: 'text.secondary', alignSelf: 'center' }} />}
          </Box>
          <Typography component="div" variant="caption" color="text.secondary" noWrap title={item.detail}>{item.detail}</Typography>
          {item.links.length > 1 && (
            <Box sx={{ display: 'flex', flexWrap: 'wrap', columnGap: 1.5, fontSize: '0.75rem' }}>
              {item.links.map((link) => <Link key={link.label + link.url} component="button" type="button" title={link.url} onClick={() => { openUrl(link.url).catch(fail); }}>{link.label}</Link>)}
            </Box>
          )}
        </Box>
        <Typography variant="caption" color="text.secondary" sx={{ flexShrink: 0 }}>{item.at > 0 && new Date(item.at).toLocaleDateString(i18n.language)}</Typography>
        <TipButton label={t(item.target ? 'library.change' : 'library.noFolder')} disabled={!item.target} aria-expanded={asking} onClick={onAsk}><EditOutlined sx={{ fontSize: 18 }} /></TipButton>
      </Box>
      {asking && (
        <Box component="form" onSubmit={start} sx={{ display: 'flex', alignItems: 'flex-start', gap: 1, pt: 1, pl: 3.25 }}>
          <TextField label={t('library.what')} helperText={item.target?.folders.length ? t('library.where', { folders: item.target.folders.join(', ') }) : t('library.newFolder')} value={request} onChange={(e) => setRequest(e.target.value)} autoFocus multiline maxRows={8} size="small" fullWidth />
          <Button type="submit" variant="contained" disableElevation disabled={!request.trim() || starting} sx={{ flexShrink: 0 }}>{t('library.start')}</Button>
        </Box>
      )}
      {problem && <Alert severity="error" sx={{ py: 0, mt: 0.5, fontSize: '0.75rem' }}>{problem}</Alert>}
    </Box>
  );
};

const ShelfView: React.FC<{ shelf: Shelf; onClose: () => void }> = ({ shelf, onClose }) => {
  const { t } = useTranslation();
  const [turn, setTurn] = useState(0);
  const [loaded, setLoaded] = useState<{ items: Item[]; left: number } | null>(null);
  const [problem, setProblem] = useState('');
  const [words, setWords] = useState('');
  const [shown, setShown] = useState(PAGE);
  const [asking, setAsking] = useState('');
  const links = useLinks();
  const linked = Boolean(links?.find((link) => link.kind === shelf)?.user);

  useEffect(() => {
    let current = true;
    const load = async () => {
      const made = await listMade().catch((): Made[] => []);
      let problem = '';
      let left = 0;
      const others: Item[] = !linked ? [] : await (shelf === 'sites'
        ? listSites().then((sites) => sites.map((site) => ofSite(site, t)))
        : listStoredFiles().then(({ files, total }) => { left = total - files.length; return files.map(ofFile); })
      ).catch((error: unknown) => { if (String(error) !== NOT_LINKED) problem = String(error); return []; });
      if (!current) return;
      const known = new Set(others.flatMap((item) => item.links.map((link) => link.url.replace(/\/$/, ''))));
      const own = made.filter((one) => Boolean(one.url) === (shelf === 'sites') && !known.has(one.url.replace(/\/$/, ''))).map(ofMade);
      setProblem(problem);
      setLoaded({ items: [...own, ...others.sort((a, b) => b.at - a.at)], left });
    };
    setLoaded(null);
    void load();
    return () => { current = false; };
  }, [shelf, turn, t, linked]);

  const wanted = words.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const found = loaded?.items.filter((item) => { const text = `${item.name} ${item.state ?? ''} ${item.detail}`.toLowerCase(); return wanted.every((word) => text.includes(word)); });
  const list = (label: string, items: Item[]) => items.length > 0 && (
    <>
      <Typography component="h3" variant="caption" color="text.secondary" sx={{ display: 'block', px: 2, pt: 1, pb: 0.5 }}>{label}</Typography>
      <Box component="ul" sx={{ m: 0, p: 0 }}>
        {items.map((item) => <Row key={item.key} item={item} asking={asking === item.key} onAsk={() => setAsking(asking === item.key ? '' : item.key)} onStarted={onClose} onOpened={onClose} />)}
      </Box>
    </>
  );
  return (
    <>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, px: 2, py: 1 }}>
        <TextField
          size="small"
          fullWidth
          autoFocus
          value={words}
          onChange={(e) => { setWords(e.target.value); setShown(PAGE); }}
          placeholder={t('library.search')}
          inputProps={{ 'aria-label': t('library.search'), spellCheck: false }}
          InputProps={{ startAdornment: <InputAdornment position="start"><Search sx={{ fontSize: 18 }} /></InputAdornment> }}
        />
        <TipButton label={t('library.refresh')} onClick={() => setTurn(turn + 1)}><Refresh sx={{ fontSize: 20 }} /></TipButton>
      </Box>
      <Box sx={{ flex: 1, overflow: 'auto', borderTop: 1, borderColor: 'divider' }}>
        {!found && <Box sx={{ textAlign: 'center', pt: 3 }}><CircularProgress size={22} aria-label={t('library.loading')} /></Box>}
        {links && !linked && <Box sx={{ p: 2, pb: 0 }}><LinkCard kind={shelf} /></Box>}
        {found && problem && <Alert severity="error" sx={{ m: 1 }}>{t('library.failed')} {problem}</Alert>}
        {found && (
          <>
            {list(t('library.made'), found.filter((item) => item.made))}
            {list(t(`library.${shelf}All`, { count: found.filter((item) => !item.made).length }), found.filter((item) => !item.made).slice(0, shown))}
            {found.filter((item) => !item.made).length > shown && <Box sx={{ textAlign: 'center', p: 1 }}><Button size="small" onClick={() => setShown(shown + PAGE)}>{t('library.more')}</Button></Box>}
            {found.length === 0 && !problem && linked && <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>{t('library.none')}</Typography>}
            {(loaded?.left ?? 0) > 0 && <Typography variant="caption" color="text.secondary" sx={{ display: 'block', p: 2 }}>{t('library.left', { count: loaded?.left })}</Typography>}
          </>
        )}
      </Box>
    </>
  );
};

/** The sites and files of the user, to open them or to have them changed. */
const LibraryDialog: React.FC<{ onClose: () => void; onCreate: () => void }> = ({ onClose, onCreate }) => {
  const { t } = useTranslation();
  const [shelf, setShelf] = useState<Shelf>('sites');
  return (
    <Dialog open onClose={onClose} maxWidth="md" fullWidth aria-label={t('library.title')} PaperProps={{ sx: { height: '85vh', borderRadius: '4px' } }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, pl: 2, pr: 1, borderBottom: 1, borderColor: 'divider' }}>
        <Tabs value={shelf} onChange={(_, chosen: Shelf) => setShelf(chosen)} sx={{ flex: 1, minHeight: 42 }}>
          {(['sites', 'files'] as const).map((one) => <Tab key={one} value={one} label={t(`library.${one}`)} sx={{ minHeight: 42, textTransform: 'none' }} />)}
        </Tabs>
        <Button size="small" startIcon={<AutoFixHigh />} onClick={onCreate}>{t('create.title')}</Button>
        <TipButton label={t('buttons.close')} onClick={onClose}><Close sx={{ fontSize: 18 }} /></TipButton>
      </Box>
      <ShelfView key={shelf} shelf={shelf} onClose={onClose} />
    </Dialog>
  );
};

export default LibraryDialog;
