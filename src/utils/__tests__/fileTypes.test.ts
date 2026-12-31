import { describe, it, expect } from 'vitest';
import { getEditorLanguage, getFileKind, holdsSecrets, loadFailedKey } from '../fileTypes';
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

  it('knows env files in all their names', () => {
    for (const path of ['/a/.env', '/a/.env.local', 'server.env', 'C:\\a\\SERVER.ENV']) {
      expect(holdsSecrets(path)).toBe(true);
      expect(getFileKind(path)).toBe('text');
    }
    for (const path of [undefined, '/a.env/b.md', 'environment', '.environment']) expect(holdsSecrets(path)).toBe(false);
  });

  it('tells a type it does not open from a file it cannot read', () => {
    expect(loadFailedKey(new Error('Unsupported file type'))).toBe('fileOperations.unsupportedType');
    expect(loadFailedKey(new Error('File not found'))).toBe('fileOperations.fileLoadFailed');
  });

  it('accepts text documents on drop but leaves images to the editor', () => {
    expect(isSupportedDocumentFile('a.html')).toBe(true);
    expect(isSupportedDocumentFile('a.csv')).toBe(true);
    expect(isSupportedDocumentFile('a.svg')).toBe(false);
    expect(isSupportedDocumentFile('a.exe')).toBe(false);
  });
});
