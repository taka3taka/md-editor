import React from 'react';
import { Box, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import LinkCard from './LinkCard';
import NotesFolderCard from './NotesFolderCard';

/** The other services the app works with. */
const LinksTab: React.FC = () => {
  const { t } = useTranslation();
  return (
    <Box>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>{t('links.help')}</Typography>
      <LinkCard kind="sites" />
      <LinkCard kind="files" />
      <LinkCard kind="notes" />
      <NotesFolderCard />
    </Box>
  );
};

export default LinksTab;
