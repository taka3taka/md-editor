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

/** An image file on its own, at 100% in its own size or fitted to the width. */
const ImageView: React.FC<ImageViewProps> = ({ filePath, version = '', zoomLevel = 1.0 }) => {
  const { t } = useTranslation();
  const src = `${convertFileSrc(filePath)}?v=${encodeURIComponent(version)}`;
  const [width, setWidth] = useState(0);
  const [failed, setFailed] = useState<string | null>(null);

  return (
    <Box sx={{ height: '100%', overflow: 'auto', p: 2, boxSizing: 'border-box' }}>
      {failed === src ? (
        <Typography color="text.secondary">{t('fileOperations.fileLoadFailed')}</Typography>
      ) : (
        <img
          src={src}
          alt={filePath.split(/[\\/]/).pop()}
          onLoad={(event) => setWidth(event.currentTarget.naturalWidth)}
          onError={() => setFailed(src)}
          style={{ display: 'block', margin: '0 auto', ...(width ? { width: `calc(min(100%, ${width}px) * ${zoomLevel})` } : { maxWidth: '100%' }) }}
        />
      )}
    </Box>
  );
};

export default ImageView;
