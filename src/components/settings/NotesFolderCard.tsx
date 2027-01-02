import React, { useEffect, useState } from 'react';
import { Box, Button, Card, CardContent, Chip, Typography } from '@mui/material';
import { Clear, FolderOpen } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { desktopApi } from '../../api/desktopApi';
import { getNotesFolder, setNotesFolder, type NotesFolder } from '../../api/projectNotesApi';

/** The folder with the notes of projects, and which repositories have one. */
const NotesFolderCard: React.FC = () => {
  const { t } = useTranslation();
  const [notes, setNotes] = useState<NotesFolder | null>(null);
  const [error, setError] = useState('');

  useEffect(() => {
    void getNotesFolder().then(setNotes).catch((e) => setError(String(e)));
  }, []);

  const change = async (folder: string) => {
    try {
      await setNotesFolder(folder);
      setNotes(await getNotesFolder());
      setError('');
    } catch (e) {
      setError(String(e));
    }
  };
  const choose = async () => {
    const folder = await desktopApi.openFolder();
    if (folder) await change(folder);
  };

  return (
    <Card sx={{ mb: 3 }}>
      <CardContent>
        <Typography variant="h6" sx={{ mb: 1 }}>{t('settings.notes.title')}</Typography>
        <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>{t('settings.notes.description')}</Typography>
        <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap', mb: 2 }}>
          <Button variant="outlined" startIcon={<FolderOpen />} onClick={() => void choose()}>{t('settings.advanced.marpThemeFolderBrowse')}</Button>
          {notes?.folder && <Button variant="text" color="error" startIcon={<Clear />} onClick={() => void change('')}>{t('settings.advanced.marpThemeFolderClear')}</Button>}
        </Box>
        {notes && (
          <Typography variant="body2" color="text.secondary" sx={{ wordBreak: 'break-all', ...(notes.folder && { fontFamily: 'monospace' }) }}>
            {notes.folder || t('settings.advanced.marpThemeFolderNone')}
          </Typography>
        )}
        {notes?.folder && (notes.repos?.length ? (
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap', mt: 1 }}>
            {[...new Set(notes.repos)].map((name) => <Chip key={name} label={name} size="small" sx={{ borderRadius: '4px' }} />)}
          </Box>
        ) : <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>{t('settings.notes.empty')}</Typography>)}
        {error && <Typography variant="body2" color="error" sx={{ mt: 1 }}>{error}</Typography>}
      </CardContent>
    </Card>
  );
};

export default NotesFolderCard;
