import React, { useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { Box, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';

interface ImageViewProps {
  filePath: string;
  /** Changes when the file does, so that the old picture is not taken from the cache. */
  version?: string;
  zoomLevel?: number;
}

/** An image file on its own, fitted to the width at 100%. */
const ImageView: React.FC<ImageViewProps> = ({ filePath, version = '', zoomLevel = 1.0 }) => {
  const { t } = useTranslation();
  const src = `${convertFileSrc(filePath)}?v=${encodeURIComponent(version)}`;
  const [failed, setFailed] = useState<string | null>(null);

  return (
    <Box sx={{ height: '100%', overflow: 'auto', p: 2, boxSizing: 'border-box' }}>
      {failed === src ? (
        <Typography color="text.secondary">{t('fileOperations.fileLoadFailed')}</Typography>
      ) : (
        <img
          src={src}
          alt={filePath.split(/[\\/]/).pop()}
          onError={() => setFailed(src)}
          style={{ display: 'block', margin: '0 auto', maxWidth: `${zoomLevel * 100}%`, ...(zoomLevel > 1 && { width: `${zoomLevel * 100}%` }) }}
        />
      )}
    </Box>
  );
};

export default ImageView;
