import { describe, it, expect } from 'vitest';
import { renderHook } from '@testing-library/react';
import { usePreviewTableScroll } from '../usePreviewTableScroll';

const TABLE = '<table><tbody><tr><td>a</td></tr></tbody></table>';

describe('usePreviewTableScroll', () => {
  it('wraps each table once, and again when the content changes', () => {
    const root = document.createElement('div');
    const ref = { current: root };
    root.innerHTML = `<p>x</p>${TABLE}${TABLE}`;
    const { rerender } = renderHook(({ html }) => usePreviewTableScroll(ref, false, html), { initialProps: { html: '1' } });
    expect(root.querySelectorAll('div.table-scroll > table')).toHaveLength(2);
    rerender({ html: '2' });
    expect(root.querySelectorAll('.table-scroll')).toHaveLength(2);
    root.innerHTML = TABLE;
    rerender({ html: '3' });
    expect(root.querySelectorAll('div.table-scroll > table')).toHaveLength(1);
  });

  it('leaves a tag written inside an attribute alone', () => {
    const root = document.createElement('div');
    root.innerHTML = '<img alt="<table onclick=x">';
    const before = root.innerHTML;
    renderHook(() => usePreviewTableScroll({ current: root }, false, '1'));
    expect(root.innerHTML).toBe(before);
  });
});
