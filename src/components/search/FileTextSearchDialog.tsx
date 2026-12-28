import React, { useRef, useState } from 'react';
import {
  Box, Button, ButtonBase, Checkbox, CircularProgress, Dialog, FormControlLabel, IconButton, MenuItem, TextField, Tooltip, Typography,
} from '@mui/material';
import { Close, FolderOpen, InsertDriveFile, Search, Stop } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import type { FoundFiles, FoundText, TextQuery } from '../../api/desktopApi';
import { baseName } from '../../utils/folderTreeUtils';
import { dirnameOf } from '../../utils/imagePathResolver';

interface FileTextSearchDialogProps {
  open: boolean;
  onClose: () => void;
  /** Where to look unless another folder is chosen. */
  rootPath?: string | null;
  onSearch: (query: TextQuery) => Promise<FoundFiles>;
  /** Makes the search return what it has found so far. */
  onStop: () => void;
  onPickFolder: () => Promise<string | null>;
  /** Without a line when it was found by its name. */
  onOpenFile: (path: string, line?: number) => void;
}

const MODES = ['all', 'any', 'phrase', 'pattern'] as const;
const DAYS = [1, 7, 30, 365];
const CHECKS = ['matchCase', 'subfolders', 'hidden'] as const;
const ELLIPSIS: React.CSSProperties = { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' };

const START = { words: '', mode: 'all' as TextQuery['mode'], exclude: '', name: '', extensions: '', days: 0, matchCase: false, subfolders: true, hidden: false };
type Conditions = typeof START;

type Result = FoundFiles & { folder: string; error?: 'invalidPattern' | 'noFolder' | 'failed' };

const errorOf = (error: unknown): Result['error'] =>
  (String(error).includes('Invalid pattern') ? 'invalidPattern' : String(error).includes('Folder not found') ? 'noFolder' : 'failed');

const FoundFile: React.FC<{ file: FoundText; folder: string; onOpenFile: (path: string, line?: number) => void }> = ({ file: { path, lines, count }, folder, onOpenFile }) => {
  const { t } = useTranslation();
  return (
    <Box component="section" aria-label={baseName(path)}>
      <ButtonBase title={path} onClick={() => onOpenFile(path)} sx={{ position: 'sticky', top: 0, display: 'flex', width: '100%', textAlign: 'left', alignItems: 'center', gap: 0.75, px: 2, py: 0.5, bgcolor: 'background.paper', fontSize: '0.8125rem', '&:hover, &:focus-visible': { color: 'primary.main' } }}>
        <InsertDriveFile color="action" sx={{ fontSize: 16 }} />
        <Box sx={{ fontWeight: 600, whiteSpace: 'nowrap' }}>{baseName(path)}</Box>
        <Box sx={{ ...ELLIPSIS, flex: 1, fontSize: '0.75rem', color: 'text.secondary' }}>{dirnameOf(path).slice(folder.length).replace(/^[\\/]+/, '')}</Box>
        {count > 0 && <Box sx={{ fontSize: '0.75rem', color: 'text.secondary' }}>{count}</Box>}
      </ButtonBase>
      {lines.map(({ number, parts }) => (
        <ButtonBase
          key={number}
          onClick={() => onOpenFile(path, number)}
          title={parts.join('')}
          sx={{ display: 'flex', width: '100%', justifyContent: 'flex-start', textAlign: 'left', gap: 1, px: 2, py: 0.375, fontSize: '0.8125rem', '&:hover, &:focus-visible': { bgcolor: 'action.hover' } }}
        >
          <Box component="span" sx={{ minWidth: 40, textAlign: 'right', color: 'text.secondary', fontVariantNumeric: 'tabular-nums' }}>{number}</Box>
          <Box component="span" sx={{ ...ELLIPSIS, whiteSpace: 'pre' }}>
            {parts.map((part, index) => (index % 2 === 0
              ? part
              : <Box component="mark" key={index} sx={{ bgcolor: 'warning.main', color: 'warning.contrastText', borderRadius: '2px' }}>{part}</Box>))}
          </Box>
        </ButtonBase>
      ))}
      {count > lines.length && <Typography variant="caption" color="text.secondary" sx={{ display: 'block', pl: 8, pb: 0.5 }}>{t('textSearch.moreLines', { count: count - lines.length })}</Typography>}
    </Box>
  );
};

/** Finds files by their text and opens them at the line. Keeps the conditions and what was found for the next time. */
const FileTextSearchDialog: React.FC<FileTextSearchDialogProps> = ({ open, onClose, rootPath, onSearch, onStop, onPickFolder, onOpenFile }) => {
  const { t } = useTranslation();
  const [conditions, setConditions] = useState<Conditions>(START);
  /** Null while it is the open folder. */
  const [chosenFolder, setChosenFolder] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [result, setResult] = useState<Result | null>(null);
  const runRef = useRef(0);
  const folder = chosenFolder ?? rootPath ?? '';
  const change = (part: Partial<Conditions>) => setConditions((current) => ({ ...current, ...part }));
  const ready = (conditions.days > 0 || [conditions.words, conditions.name, conditions.extensions].some((value) => value.trim() !== '')) && folder.trim() !== '';

  const search = async () => {
    if (!ready || searching) return;
    const run = runRef.current + 1;
    runRef.current = run;
    const { days, subfolders, ...rest } = conditions;
    const where = folder.trim();
    setSearching(true);
    const found = await onSearch({ ...rest, folder: where, days: days || null, flat: !subfolders })
      .then((files): Result => ({ ...files, folder: where }), (error): Result => ({ files: [], incomplete: false, folder: where, error: errorOf(error) }));
    if (runRef.current !== run) return;
    setResult(found);
    setSearching(false);
  };
  const pickFolder = async () => {
    const picked = await onPickFolder();
    if (picked) setChosenFolder(picked);
  };

  const summary = result && (result.error ? t(`textSearch.${result.error}`)
    : [result.files.length > 0 || !result.incomplete ? t(result.files.length > 0 ? 'textSearch.found' : 'textSearch.empty', { count: result.files.length }) : '', result.incomplete ? t('textSearch.incomplete') : ''].filter(Boolean).join(' '));
  const text = (name: 'exclude' | 'name' | 'extensions') => (
    <TextField size="small" label={t(`textSearch.${name}`)} value={conditions[name]} onChange={(e) => change({ [name]: e.target.value })} inputProps={{ spellCheck: false }} />
  );

  return (
    // The editor gets the keyboard, not the button that opened this
    <Dialog open={open} onClose={onClose} disableRestoreFocus maxWidth="md" fullWidth aria-label={t('textSearch.title')} PaperProps={{ sx: { height: '85vh', borderRadius: '4px' } }}>
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, pl: 2, pr: 1, py: 0.5, borderBottom: 1, borderColor: 'divider' }}>
        <Typography variant="subtitle2" component="h2" noWrap sx={{ flex: 1 }}>{t('textSearch.title')}</Typography>
        <Button size="small" color="inherit" onClick={() => { setConditions(START); setChosenFolder(null); }}>{t('textSearch.reset')}</Button>
        <Tooltip title={t('buttons.close')}><IconButton size="small" aria-label={t('buttons.close')} onClick={onClose}><Close sx={{ fontSize: 18 }} /></IconButton></Tooltip>
      </Box>
      <Box
        component="form"
        onSubmit={(e) => { e.preventDefault(); void search(); }}
        // 229: the Enter that only confirms Japanese input
        onKeyDown={(e) => { if (e.key === 'Enter' && (e.nativeEvent.isComposing || e.keyCode === 229)) e.preventDefault(); }}
        sx={{ display: 'flex', flexDirection: 'column', gap: 1.25, p: 1.5, borderBottom: 1, borderColor: 'divider', '& .MuiInputBase-root': { fontSize: '0.8125rem' } }}
      >
        <Box sx={{ display: 'flex', gap: 1 }}>
          <TextField size="small" autoFocus sx={{ flex: 1 }} label={t('textSearch.words')} value={conditions.words} onChange={(e) => change({ words: e.target.value })} onFocus={(e) => e.target.select()} inputProps={{ spellCheck: false }} />
          <TextField select size="small" sx={{ width: 190 }} label={t('textSearch.mode')} value={conditions.mode} onChange={(e) => change({ mode: e.target.value as Conditions['mode'] })}>
            {MODES.map((mode) => <MenuItem key={mode} value={mode} dense>{t(`textSearch.modes.${mode}`)}</MenuItem>)}
          </TextField>
          {searching
            ? <Button variant="outlined" startIcon={<Stop />} onClick={onStop} sx={{ minWidth: 96 }}>{t('textSearch.stop')}</Button>
            : <Button type="submit" variant="contained" disableElevation startIcon={<Search />} disabled={!ready} sx={{ minWidth: 96 }}>{t('textSearch.search')}</Button>}
        </Box>
        <Box sx={{ display: 'flex', gap: 1 }}>
          <TextField size="small" sx={{ flex: 1 }} label={t('textSearch.folder')} value={folder} onChange={(e) => setChosenFolder(e.target.value)} inputProps={{ spellCheck: false }} />
          <Button variant="outlined" startIcon={<FolderOpen />} onClick={() => void pickFolder()} sx={{ minWidth: 96 }}>{t('textSearch.pickFolder')}</Button>
        </Box>
        <Box sx={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 1 }}>
          {text('exclude')}
          {text('name')}
          {text('extensions')}
          <TextField select size="small" label={t('textSearch.changed')} value={conditions.days} onChange={(e) => change({ days: Number(e.target.value) })}>
            <MenuItem value={0} dense>{t('textSearch.anyTime')}</MenuItem>
            {DAYS.map((days) => <MenuItem key={days} value={days} dense>{t('textSearch.lastDays', { count: days })}</MenuItem>)}
          </TextField>
        </Box>
        <Box sx={{ display: 'flex', flexWrap: 'wrap', columnGap: 2 }}>
          {CHECKS.map((name) => (
            <FormControlLabel
              key={name}
              control={<Checkbox size="small" checked={conditions[name]} onChange={(e) => change({ [name]: e.target.checked })} sx={{ p: 0.5 }} />}
              label={<Typography variant="caption">{t(`textSearch.${name}`)}</Typography>}
            />
          ))}
        </Box>
      </Box>
      <Box sx={{ flex: 1, overflow: 'auto', pb: 1, opacity: searching ? 0.5 : 1 }}>
        {searching && <Box sx={{ textAlign: 'center', pt: 2 }}><CircularProgress size={22} aria-label={t('textSearch.searching')} /></Box>}
        {summary && <Typography role="status" variant="caption" color={result?.error ? 'error' : 'text.secondary'} sx={{ display: 'block', px: 2, py: 1 }}>{summary}</Typography>}
        {result?.files.map((file) => <FoundFile key={file.path} file={file} folder={result.folder} onOpenFile={onOpenFile} />)}
      </Box>
    </Dialog>
  );
};

export default FileTextSearchDialog;
