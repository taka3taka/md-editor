import React, { useEffect, useRef, useState } from 'react';
import { Box, Typography } from '@mui/material';
import { desktopApi } from '../api/desktopApi';
import { inlineHtmlAssets } from '../utils/htmlAssets';

interface HtmlPreviewProps {
  content: string;
  filePath?: string;
  zoomLevel?: number;
}

/**
 * Rendered view of an HTML document. The iframe is fully sandboxed (empty
 * `sandbox`): scripts, forms, popups and same-origin access are all blocked,
 * so an opened file can never reach the app or its file commands.
 */
const HtmlPreview: React.FC<HtmlPreviewProps> = ({ content, filePath, zoomLevel = 1.0 }) => {
  const [resolved, setResolved] = useState('');
  // Stylesheets are read once per document, not on every keystroke. Switching
  // tabs reads them again.
  const cssCache = useRef<{ filePath?: string; files: Map<string, Promise<string>> }>({ files: new Map() });

  useEffect(() => {
    if (!filePath) return;
    if (cssCache.current.filePath !== filePath) {
      cssCache.current = { filePath, files: new Map() };
    }
    const { files } = cssCache.current;
    const readCss = (path: string) => {
      let file = files.get(path);
      if (!file) {
        file = desktopApi.readFileFromPath(path);
        files.set(path, file);
      }
      return file;
    };
    let cancelled = false;
    inlineHtmlAssets(content, filePath, readCss).then((html) => {
      if (!cancelled) setResolved(html);
    });
    return () => {
      cancelled = true;
    };
  }, [content, filePath]);

  return (
  <Box sx={{ height: '100%', display: 'flex', flexDirection: 'column' }}>
    <Box sx={{ p: 1, borderBottom: 1, borderColor: 'divider', display: 'flex', alignItems: 'center', minHeight: 47, boxSizing: 'border-box' }}>
      <Typography variant="subtitle2" color="text.secondary">
        Preview
      </Typography>
    </Box>
    <Box sx={{ flex: 1, overflow: 'hidden', backgroundColor: '#ffffff' }}>
      <iframe
        title="HTML preview"
        sandbox=""
        srcDoc={filePath ? resolved : content}
        style={{ width: '100%', height: '100%', border: 'none', zoom: zoomLevel }}
      />
    </Box>
  </Box>
  );
};

export default HtmlPreview;
