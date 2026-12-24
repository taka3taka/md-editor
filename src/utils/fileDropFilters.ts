import { TEXT_EXTENSIONS } from './fileTypes';

/**
 * Whether a dropped/opened path is a document the app can open directly.
 * Image drops are handled separately by the editor, so SVG is left to it.
 */
export function isSupportedDocumentFile(path: string): boolean {
  const lower = path.toLowerCase();
  return TEXT_EXTENSIONS.some((ext) => ext !== 'svg' && lower.endsWith(`.${ext}`));
}
