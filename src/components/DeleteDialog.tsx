import React, { useEffect, useState } from 'react';
import { Button, Dialog, DialogActions, DialogContent, DialogContentText, DialogTitle } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { baseName } from '../utils/folderTreeUtils';

interface DeleteDialogProps {
  /** Files and folders to remove. The dialog is open while there are any. */
  paths: string[];
  /** An open tab with unsaved changes belongs to them. */
  closesUnsaved: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/** Asks before files or folders go to the trash. */
const DeleteDialog: React.FC<DeleteDialogProps> = ({ paths, closesUnsaved, onConfirm, onCancel }) => {
  const { t } = useTranslation();
  // Keep the text while the dialog fades out
  const [shown, setShown] = useState({ paths, closesUnsaved });
  useEffect(() => {
    if (paths.length > 0) setShown({ paths, closesUnsaved });
  }, [paths, closesUnsaved]);

  return (
    <Dialog open={paths.length > 0} onClose={onCancel} maxWidth="xs" fullWidth>
      <DialogTitle sx={{ fontSize: '1rem', pb: 1 }}>{t('folderTree.deleteTitle')}</DialogTitle>
      <DialogContent>
        <DialogContentText component="div" sx={{ fontSize: '0.8125rem', overflowWrap: 'anywhere' }}>
          {shown.paths.length === 1
            ? t('folderTree.deleteMessage', { name: baseName(shown.paths[0]) })
            : t('folderTree.deleteMessageMany', { count: shown.paths.length })}
        </DialogContentText>
        {shown.closesUnsaved && (
          <DialogContentText color="error" sx={{ mt: 1, fontSize: '0.8125rem' }}>{t('folderTree.deleteUnsaved')}</DialogContentText>
        )}
      </DialogContent>
      <DialogActions>
        <Button size="small" onClick={onCancel}>{t('buttons.cancel')}</Button>
        <Button size="small" onClick={onConfirm} color="error" variant="contained" autoFocus>{t('folderTree.deleteConfirm')}</Button>
      </DialogActions>
    </Dialog>
  );
};

export default DeleteDialog;
