import React from 'react';
import { Button, Dialog, DialogActions, DialogContent, DialogContentText, DialogTitle } from '@mui/material';
import { useTranslation } from 'react-i18next';

interface TerminalCloseDialogProps {
  /** The terminal asked about; closed without one. */
  terminal: { name: string; agent: boolean; busy: boolean } | null;
  onCancel: () => void;
  onConfirm: () => void;
}

/** Asks before a terminal is ended, as its button is easily hit by mistake. */
const TerminalCloseDialog: React.FC<TerminalCloseDialogProps> = ({ terminal, onCancel, onConfirm }) => {
  const { t } = useTranslation();
  return (
    <Dialog open={Boolean(terminal)} onClose={onCancel} maxWidth="xs" fullWidth>
      {terminal && (
        <>
          <DialogTitle sx={{ fontSize: '1rem', pb: 1, overflowWrap: 'anywhere' }}>{t('terminal.closeConfirm', { name: terminal.name })}</DialogTitle>
          <DialogContent>
            {terminal.busy && <DialogContentText color="error" sx={{ mb: 1, fontSize: '0.8125rem' }}>{t('terminal.closeBusy')}</DialogContentText>}
            <DialogContentText sx={{ fontSize: '0.8125rem' }}>{t(terminal.agent ? 'terminal.closeAgent' : 'terminal.closeShell')}</DialogContentText>
          </DialogContent>
          <DialogActions>
            {/* Enter pressed by mistake leaves the terminal alone */}
            <Button size="small" autoFocus onClick={onCancel}>{t('claude.cancel')}</Button>
            <Button size="small" color="error" onClick={onConfirm}>{t('terminal.close')}</Button>
          </DialogActions>
        </>
      )}
    </Dialog>
  );
};

export default TerminalCloseDialog;
