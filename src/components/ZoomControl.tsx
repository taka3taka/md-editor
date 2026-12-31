import React from 'react';
import { Box, ButtonBase, IconButton, Tooltip } from '@mui/material';
import { Add, Remove } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';

export interface ZoomControlProps {
  percentage: number;
  canZoomIn: boolean;
  canZoomOut: boolean;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onReset: () => void;
}

/** Makes the file on screen larger or smaller, from the corner of its view. */
const ZoomControl: React.FC<ZoomControlProps> = ({ percentage, canZoomIn, canZoomOut, onZoomIn, onZoomOut, onReset }) => {
  const { t } = useTranslation();
  const button = (label: string, Icon: typeof Add, enabled: boolean, onClick: () => void) => (
    <Tooltip title={label} placement="top">
      <span>
        <IconButton size="small" color="inherit" aria-label={label} disabled={!enabled} onClick={onClick} sx={{ p: '3px', borderRadius: '3px' }}>
          <Icon sx={{ fontSize: 16 }} />
        </IconButton>
      </span>
    </Tooltip>
  );
  return (
    <Box
      data-testid="zoom-control"
      sx={{
        position: 'absolute', right: 20, bottom: 14, zIndex: 5, display: 'flex', alignItems: 'center', p: '1px',
        bgcolor: 'background.paper', color: 'text.secondary', border: 1, borderColor: 'divider', borderRadius: '4px',
        '@media print': { display: 'none' },
      }}
    >
      {button(t('tooltips.zoomOut'), Remove, canZoomOut, onZoomOut)}
      <Tooltip title={t('tooltips.resetZoom')} placement="top">
        <ButtonBase onClick={onReset} sx={{ minWidth: 40, py: '3px', fontSize: '0.6875rem', borderRadius: '3px', '&:hover': { bgcolor: 'action.hover' } }}>{percentage}%</ButtonBase>
      </Tooltip>
      {button(t('tooltips.zoomIn'), Add, canZoomIn, onZoomIn)}
    </Box>
  );
};

export default ZoomControl;
