import { invoke } from '@tauri-apps/api/core';

/** An app or a site of the user. */
export interface Site {
  slug: string;
  name: string;
  category: string;
  summary: string;
  status: string;
  lastCommitAt: string | null;
  updatedAt: string;
  links: { label: string; url: string }[];
  /** Those on this computer. */
  folders: string[];
  /** About the app. */
  page: string;
}

/** A file the user keeps elsewhere. */
export interface StoredFile {
  path: string;
  displayName: string;
  sizeBytes: number;
  isShared: boolean;
  updatedAt: string;
  page: string;
}

export const listSites = () => invoke<Site[]>('library_sites');
/** The latest first. `total` can be more than there are in `files`. */
export const listStoredFiles = () => invoke<{ files: StoredFile[]; total: number }>('library_files');
