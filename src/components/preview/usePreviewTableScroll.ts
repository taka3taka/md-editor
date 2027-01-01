import { useLayoutEffect } from 'react';
import type { RefObject } from 'react';

export const TABLE_SCROLL_CLASS = 'table-scroll';

/**
 * Puts every table in a box of its own that scrolls sideways. The preview clips
 * whatever paints outside it, so a table wider than the pane lost its right edge.
 *
 * Done on the rendered elements, not on the sanitized HTML string: an attribute
 * value may legally contain `<table`, and rewriting it would undo the sanitizing.
 */
export function usePreviewTableScroll(previewRef: RefObject<HTMLDivElement | null>, isMarp: boolean, htmlContent: string): void {
  useLayoutEffect(() => {
    previewRef.current?.querySelectorAll('table').forEach((table) => {
      if (table.parentElement?.classList.contains(TABLE_SCROLL_CLASS)) return;
      const box = document.createElement('div');
      box.className = TABLE_SCROLL_CLASS;
      table.replaceWith(box);
      box.appendChild(table);
    });
  }, [previewRef, isMarp, htmlContent]);
}
