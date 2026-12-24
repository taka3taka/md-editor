import { describe, it, expect } from 'vitest';
import { getEditorLanguage, getFileKind } from '../fileTypes';
import { isSupportedDocumentFile } from '../fileDropFilters';

describe('fileTypes', () => {
  it('keeps untitled and extension-less documents as Markdown', () => {
    for (const path of [undefined, 'a.md', 'C:\\docs\\README']) {
      expect(getFileKind(path)).toBe('markdown');
    }
  });

  it('separates HTML from other text files', () => {
    expect(getFileKind('page.HTM')).toBe('html');
    expect(getFileKind('data.json')).toBe('text');
    expect(getFileKind('a.TXT')).toBe('text');
    expect(getEditorLanguage('a.txt')).toBe('plaintext');
    expect(getEditorLanguage('data.json')).toBe('json');
    expect(getEditorLanguage('app.tsx')).toBe('typescript');
  });

  it('accepts text documents on drop but leaves images to the editor', () => {
    expect(isSupportedDocumentFile('a.html')).toBe(true);
    expect(isSupportedDocumentFile('a.csv')).toBe(true);
    expect(isSupportedDocumentFile('a.svg')).toBe(false);
    expect(isSupportedDocumentFile('a.exe')).toBe(false);
  });
});
