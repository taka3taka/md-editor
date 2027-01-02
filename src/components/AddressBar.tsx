import React, { useEffect, useRef, useState } from 'react';
import { Box, InputBase } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { PANEL_ROW_SX } from '../constants/layout';

interface Address { path: string; isDirectory: boolean; line: number | null }

const ID = 'address-bar';

/** Once it is on screen. */
export const focusAddressBar = () => setTimeout(() => document.getElementById(ID)?.focus());

/** Tells where the file on screen is, and opens the file or folder whose path is typed into it. */
const AddressBar: React.FC<{
  path?: string;
  onResolve: (text: string) => Promise<Address | null>;
  onOpenFile: (path: string, line: number | null) => void;
  onOpenFolder?: (path: string) => void;
  /** Buttons behind the field. */
  children?: React.ReactNode;
}> = ({ path = '', onResolve, onOpenFile, onOpenFolder, children }) => {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLInputElement>(null);
  /** What was typed and not opened yet. */
  const [draft, setDraft] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);

  const change = (text: string | null) => {
    setDraft(text);
    setMissing(false);
  };
  useEffect(() => change(null), [path]);

  // The end of a long path tells more than its beginning
  const showEnd = () => {
    const input = inputRef.current;
    if (input) input.scrollLeft = input.scrollWidth;
  };
  useEffect(() => {
    if (draft === null && document.activeElement !== inputRef.current) showEnd();
  }, [draft, path]);

  const open = async () => {
    const text = inputRef.current?.value ?? '';
    if (!text.trim()) return;
    const found = await onResolve(text).catch(() => null);
    // Something else was typed in the meantime
    if (inputRef.current?.value !== text) return;
    if (!found) {
      setMissing(true);
      return;
    }
    change(null);
    inputRef.current.blur();
    if (found.isDirectory) onOpenFolder?.(found.path);
    else onOpenFile(found.path, found.line);
  };

  return (
    <Box sx={{ ...PANEL_ROW_SX, gap: 1, borderBottom: 1, borderColor: 'divider', bgcolor: 'background.paper' }}>
      <InputBase
        fullWidth
        id={ID}
        inputRef={inputRef}
        value={draft ?? path}
        placeholder={t('address.placeholder')}
        onChange={(e) => change(e.target.value)}
        onFocus={(e) => e.target.select()}
        onBlur={showEnd}
        onKeyDown={(e) => {
          // Enter also ends the conversion of Japanese
          if (e.nativeEvent.isComposing) return;
          if (e.key === 'Enter') void open();
          else if (e.key === 'Escape') {
            change(null);
            inputRef.current?.blur();
          } else return;
          e.preventDefault();
          e.stopPropagation();
        }}
        inputProps={{ 'aria-label': t('address.label'), 'aria-invalid': missing, spellCheck: false, autoCapitalize: 'off', autoCorrect: 'off', autoComplete: 'off' }}
        sx={{
          fontSize: '0.75rem', px: 1, borderRadius: '4px', border: '1px solid', borderColor: missing ? 'error.main' : 'divider',
          '&.Mui-focused': { borderColor: missing ? 'error.main' : 'primary.main' },
          '& input': { py: '3px', height: 'auto' },
        }}
      />
      {missing && <Box role="alert" sx={{ flexShrink: 0, fontSize: '0.75rem', color: 'error.main' }}>{t('address.missing')}</Box>}
      {children}
    </Box>
  );
};

export default AddressBar;
