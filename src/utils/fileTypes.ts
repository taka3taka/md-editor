/**
 * File types the app opens as documents. Markdown keeps the full editing and
 * preview features, HTML gets a rendered preview, everything else is edited as
 * plain text with syntax highlighting only.
 *
 * Keep TEXT_EXTENSIONS in sync with `TEXT_EXTENSIONS` in
 * src-tauri/src/commands.rs, which enforces the same list on read and save.
 * `env` has a check of its own there.
 */
const LANGUAGES: Record<string, string> = {
  md: 'markdown', markdown: 'markdown',
  txt: 'plaintext',
  html: 'html', htm: 'html',
  css: 'css', scss: 'scss', less: 'less',
  js: 'javascript', mjs: 'javascript', cjs: 'javascript', jsx: 'javascript',
  ts: 'typescript', tsx: 'typescript',
  json: 'json', jsonl: 'plaintext',
  yaml: 'yaml', yml: 'yaml',
  toml: 'ini', ini: 'ini', cfg: 'ini', conf: 'ini', properties: 'ini',
  xml: 'xml', svg: 'xml',
  csv: 'plaintext', tsv: 'plaintext', log: 'plaintext',
  py: 'python', rs: 'rust', go: 'go', java: 'java', kt: 'kotlin', swift: 'swift',
  c: 'cpp', h: 'cpp', cpp: 'cpp', hpp: 'cpp', cs: 'csharp',
  env: 'ini',
  rb: 'ruby', php: 'php', sql: 'sql',
};

export const TEXT_EXTENSIONS = Object.keys(LANGUAGES);

/** Shown but not edited. Keep in sync with `IMAGE_EXTENSIONS` in commands.rs. SVG is text. */
const IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'bmp', 'ico'];

export type FileKind = 'markdown' | 'html' | 'text' | 'image';

const extensionOf = (path: string): string => {
  const name = path.split(/[\\/]/).pop() ?? '';
  if (/^\.env(\.|$)/i.test(name)) return 'env';
  const dot = name.lastIndexOf('.');
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : '';
};

/** What to tell when a file could not be opened. */
export const loadFailedKey = (error: unknown) =>
  String(error).includes('Unsupported file type') ? 'fileOperations.unsupportedType' : 'fileOperations.fileLoadFailed';

/** Its content must not be kept anywhere else. See `is_env_file` in commands.rs. */
export const holdsSecrets = (path: string | undefined) => path !== undefined && extensionOf(path) === 'env';

/** Untitled and extension-less documents are treated as Markdown, as before. */
export const getEditorLanguage = (path: string | undefined): string => {
  const ext = path ? extensionOf(path) : '';
  return ext ? LANGUAGES[ext] ?? 'plaintext' : 'markdown';
};

export const getFileKind = (path: string | undefined): FileKind => {
  if (path && IMAGE_EXTENSIONS.includes(extensionOf(path))) return 'image';
  const language = getEditorLanguage(path);
  return language === 'markdown' || language === 'html' ? language : 'text';
};
