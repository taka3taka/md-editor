import { open, save } from '@tauri-apps/plugin-dialog';
import { readTextFile, writeTextFile } from '@tauri-apps/plugin-fs';
import { getFileKind, TEXT_EXTENSIONS } from '../utils/fileTypes';
import { invoke } from '@tauri-apps/api/core';

export interface FoundFiles {
  /** In the order of the tree. */
  files: FoundText[];
  /** There are more, or it took too long. */
  incomplete: boolean;
}

export interface FoundText {
  path: string;
  /** The first of `count` lines, numbered from 1. Every second part is something that was found. */
  lines: { number: number; parts: string[] }[];
  count: number;
}

export interface TextQuery {
  folder: string;
  words: string;
  /** Every word, one of them, the words as they are, or a regular expression. */
  mode: 'all' | 'any' | 'phrase' | 'pattern';
  /** Files with one of these words are left out. */
  exclude: string;
  matchCase: boolean;
  /** Words in the name of the file. */
  name: string;
  /** Such as `md, txt`. */
  extensions: string;
  /** Changed in the last days. */
  days: number | null;
  /** Without the folders below. */
  flat: boolean;
  /** Also hidden files and `node_modules`. */
  hidden: boolean;
}

export interface DirEntry {
  name: string;
  path: string;
  is_directory: boolean;
}

export interface FileResponse {
  content: string;
  filePath?: string;
  error?: string;
}

export interface SaveResponse {
  success: boolean;
  filePath?: string;
  error?: string;
}

export interface FileHashInfo {
  hash: string;
  modified_time: number;
  file_size: number;
}

/**
 * Save dialog filters. The document's own extension comes first so the dialog
 * does not append `.md` to e.g. `data.json`.
 */
const saveFilters = (currentPath?: string) => {
  const ext = currentPath?.match(/\.([^./\\]+)$/)?.[1].toLowerCase();
  const own = ext && ext !== 'md' && TEXT_EXTENSIONS.includes(ext)
    ? [{ name: `${ext.toUpperCase()} Files`, extensions: [ext] }]
    : [];
  return [
    ...own,
    { name: 'Markdown Files', extensions: ['md'] },
    { name: 'Text Files', extensions: ['txt'] },
    { name: 'All Files', extensions: ['*'] },
  ];
};

export const desktopApi = {
  // Get pending file paths from Rust backend
  async getPendingFilePaths(): Promise<string[]> {
    try {
      const paths = await invoke<string[]>('get_pending_file_paths_command');
      return paths;
    } catch (error: unknown) {
      console.error('Error getting pending file paths:', error);
      return [];
    }
  },

  // Log message to Rust console
  async logToRust(message: string): Promise<void> {
    try {
      await invoke('log_from_frontend', { message });
    } catch (error: unknown) {
      console.error('Error logging to Rust:', error);
    }
  },

  // Notify Rust that frontend is ready
  async setFrontendReady(): Promise<void> {
    try {
      await invoke('set_frontend_ready_command');
    } catch (error: unknown) {
      console.error('Error setting frontend ready:', error);
    }
  },
  // Open file
  async openFile(): Promise<FileResponse> {
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: 'Markdown Files',
            extensions: ['md', 'txt']
          },
          {
            name: 'Text Files',
            extensions: TEXT_EXTENSIONS
          },
          {
            name: 'All Files',
            extensions: ['*']
          }
        ]
      });

      if (!selected || Array.isArray(selected)) {
        return { content: '', error: 'No file selected' };
      }

      const content = await invoke<string>('read_file', { path: selected });
      return { content, filePath: selected };
    } catch (error: unknown) {
      console.error('Error opening file:', error);
      const errorMessage = error instanceof Error ? error.message : String(error);
      return { content: '', error: errorMessage };
    }
  },

  // Save file (always open dialog)
  async saveFile(content: string, currentPath?: string): Promise<SaveResponse> {
    try {

      // Always open dialog
      const selected = await save({
        defaultPath: currentPath, // Set existing path as default if available
        filters: saveFilters(currentPath)
      });

      if (!selected) {
        return { success: false, error: 'Save cancelled by user' };
      }

      await writeTextFile(selected, content);
      return { success: true, filePath: selected };
    } catch (error: unknown) {
      console.error('Error saving file:', error);
      if (error instanceof Error) {
        console.error('Error name:', error.name);
        console.error('Error message:', error.message);
        console.error('Error stack:', error.stack);
      }
      const errorMessage = error instanceof Error ? error.message : 'Failed to save file';
      return { success: false, error: errorMessage };
    }
  },

  // Save file as
  async saveFileAs(content: string, currentPath?: string): Promise<SaveResponse> {
    try {

      const selected = await save({
        defaultPath: currentPath,
        filters: saveFilters(currentPath)
      });

      if (!selected) {
        return { success: false, error: 'No save location selected' };
      }

      await writeTextFile(selected, content);
      return { success: true, filePath: selected };
    } catch (error: unknown) {
      console.error('Error saving file as:', error);
      if (error instanceof Error) {
        console.error('Error name:', error.name);
        console.error('Error message:', error.message);
        console.error('Error stack:', error.stack);
      }
      const errorMessage = error instanceof Error ? error.message : 'Failed to save file';
      return { success: false, error: errorMessage };
    }
  },

  // Read file from file path (uses Rust command to bypass FS plugin scope restrictions)
  // An image has no text: its tab stays empty and the view loads the file itself.
  async readFileByPath(filePath: string): Promise<FileResponse> {
    try {
      if (getFileKind(filePath) === 'image') {
        await invoke('allow_image', { path: filePath });
        return { content: '', filePath };
      }
      const content = await invoke<string>('read_file', { path: filePath });
      return { content, filePath };
    } catch (error: unknown) {
      console.error('Error reading file by path:', error);
      const errorMessage = error instanceof Error ? error.message : String(error);
      return { content: '', error: errorMessage };
    }
  },

  // Read file from file path (for restoration)
  /** What a path typed by the user means. Null when there is no such file or folder. */
  async resolveAddress(text: string, folders: string[]): Promise<{ path: string; isDirectory: boolean; line: number | null } | null> {
    return invoke('resolve_address', { text, folders });
  },

  async readFileFromPath(filePath: string): Promise<string> {
    try {
      const content = await invoke<string>('read_file', { path: filePath });
      return content;
    } catch (error: unknown) {
      console.error('Error reading file from path:', error);
      throw error;
    }
  },

  // Save to file path. Uses the custom Rust `save_file` command (std::fs::write)
  // instead of the FS plugin's writeTextFile, because the FS plugin enforces a
  // static capabilities scope ($HOME/$DESKTOP/$DOCUMENT/$DOWNLOAD) that
  // rejects paths from OS-level file association launches on Windows
  // (e.g. files on G:\, network drives, Google Drive). The dialog-based
  // saveFile/saveFileAs paths still work with the FS plugin because the
  // dialog grants per-file runtime scope, but path-based save (used after
  // file-association open + reload) doesn't have that scope.
  async saveFileToPath(filePath: string, content: string): Promise<SaveResponse> {
    try {
      await invoke('save_file', { path: filePath, content });
      return { success: true, filePath };
    } catch (error: unknown) {
      console.error('Error saving file to path:', error);
      const errorMessage = error instanceof Error ? error.message : String(error);
      return { success: false, error: errorMessage };
    }
  },

  // Open multiple files
  async openMultipleFiles(): Promise<FileResponse[]> {
    try {
      const selected = await open({
        multiple: true,
        filters: [
          {
            name: 'Markdown Files',
            extensions: ['md', 'txt']
          },
          {
            name: 'Text Files',
            extensions: TEXT_EXTENSIONS
          },
          {
            name: 'All Files',
            extensions: ['*']
          }
        ]
      });

      if (!selected || !Array.isArray(selected)) {
        return [];
      }

      const results: FileResponse[] = [];
      for (const filePath of selected) {
        try {
          const content = await invoke<string>('read_file', { path: filePath });
          results.push({ content, filePath });
        } catch (error: unknown) {
          console.error(`Error reading file ${filePath}:`, error);
          const errorMessage = error instanceof Error ? error.message : String(error);
          results.push({ content: '', filePath, error: errorMessage });
        }
      }

      return results;
    } catch (error: unknown) {
      console.error('Error opening multiple files:', error);
      return [];
    }
  },

  // Get file hash
  async getFileHash(filePath: string): Promise<FileHashInfo> {
    try {
      const hashInfo = await invoke<FileHashInfo>('get_file_hash', { path: filePath });
      return hashInfo;
    } catch (error: unknown) {
      console.error('Error getting file hash:', error);
      throw error;
    }
  },

  // Save HTML file
  async saveHtmlFile(
    htmlContent: string,
    defaultName: string = 'markdown-export.html',
  ): Promise<SaveResponse> {
    try {

      const selected = await save({
        defaultPath: defaultName,
        filters: [
          {
            name: 'HTML Files',
            extensions: ['html', 'htm']
          },
          {
            name: 'All Files',
            extensions: ['*']
          }
        ]
      });

      if (!selected) {
        return { success: false, error: 'Save cancelled by user' };
      }

      await writeTextFile(selected, htmlContent);
      return { success: true, filePath: selected };
    } catch (error: unknown) {
      console.error('Error saving HTML file:', error);
      const errorMessage = error instanceof Error ? error.message : 'Failed to save HTML file';
      return { success: false, error: errorMessage };
    }
  },

  // Export the document as PDF. The renderer builds a fully self-contained HTML
  // string; the Rust side renders it in a hidden webview and prints it to PDF
  // natively (no bundled Chromium, no window.print() — which is a no-op in
  // macOS WKWebView). `page` is the PDF page geometry in inches.
  // `onExportStarted` fires once the user confirms the save dialog, right
  // before the (potentially slow) native render/print/recompress pipeline —
  // callers use it to show a progress indicator that excludes dialog time.
  async exportPdfFile(
    html: string,
    page: { widthInch: number; heightInch: number; marginInch: number },
    defaultName: string = 'markdown-export.pdf',
    onExportStarted?: () => void,
  ): Promise<SaveResponse> {
    try {
      const selected = await save({
        defaultPath: defaultName,
        filters: [
          { name: 'PDF Files', extensions: ['pdf'] },
          { name: 'All Files', extensions: ['*'] },
        ],
      });

      if (!selected) {
        return { success: false, error: 'Save cancelled by user' };
      }

      onExportStarted?.();
      await invoke('export_pdf', { html, outputPath: selected, page });
      return { success: true, filePath: selected };
    } catch (error: unknown) {
      console.error('Error exporting PDF file:', error);
      const errorMessage = error instanceof Error ? error.message : 'Failed to export PDF file';
      return { success: false, error: errorMessage };
    }
  },

  // Export settings file
  async exportSettingsFile(settingsJson: string, fileName = 'bokuchi-settings.json'): Promise<SaveResponse> {
    try {

      const selected = await save({
        defaultPath: fileName,
        filters: [
          {
            name: 'JSON Files',
            extensions: ['json']
          },
          {
            name: 'All Files',
            extensions: ['*']
          }
        ]
      });

      if (!selected) {
        return { success: false, error: 'Export cancelled by user' };
      }

      await writeTextFile(selected, settingsJson);
      return { success: true, filePath: selected };
    } catch (error: unknown) {
      console.error('Error saving settings file:', error);
      const errorMessage = error instanceof Error ? error.message : 'Failed to save settings file';
      return { success: false, error: errorMessage };
    }
  },

  // Import settings file
  async importSettingsFile(): Promise<FileResponse> {
    try {

      const selected = await open({
        multiple: false,
        filters: [
          {
            name: 'JSON Files',
            extensions: ['json']
          },
          {
            name: 'All Files',
            extensions: ['*']
          }
        ]
      });

      if (!selected || Array.isArray(selected)) {
        return { content: '', error: 'No file selected' };
      }

      const content = await readTextFile(selected);
      return { content, filePath: selected };
    } catch (error: unknown) {
      console.error('Error importing settings file:', error);
      const errorMessage = error instanceof Error ? error.message : 'Failed to import settings file';
      return { content: '', error: errorMessage };
    }
  },

  // Save YAML file (with dialog)
  async saveYamlFile(content: string, defaultFileName?: string): Promise<SaveResponse> {
    try {

      const selected = await save({
        defaultPath: defaultFileName || 'variables.yaml',
        filters: [
          {
            name: 'YAML Files',
            extensions: ['yaml', 'yml']
          },
          {
            name: 'All Files',
            extensions: ['*']
          }
        ]
      });

      if (!selected) {
        return { success: false, error: 'Save cancelled by user' };
      }

      await writeTextFile(selected, content);
      return { success: true, filePath: selected };
    } catch (error: unknown) {
      console.error('Error saving YAML file:', error);
      const errorMessage = error instanceof Error ? error.message : 'Failed to save YAML file';
      return { success: false, error: errorMessage };
    }
  },

  // Open YAML file (with dialog)
  async openYamlFile(): Promise<FileResponse> {
    try {

      const selected = await open({
        filters: [
          {
            name: 'YAML Files',
            extensions: ['yaml', 'yml']
          },
          {
            name: 'All Files',
            extensions: ['*']
          }
        ]
      });

      if (!selected) {
        return { content: '', error: 'File selection cancelled by user' };
      }

      const content = await readTextFile(selected);
      return { content, filePath: selected };
    } catch (error: unknown) {
      console.error('Error opening YAML file:', error);
      const errorMessage = error instanceof Error ? error.message : 'Failed to open YAML file';
      return { content: '', error: errorMessage };
    }
  },

  // Open folder dialog
  async openFolder(): Promise<string | null> {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
      });

      if (!selected || Array.isArray(selected)) {
        return null;
      }

      return selected;
    } catch (error: unknown) {
      console.error('Error opening folder:', error);
      return null;
    }
  },

  // Rename file
  async renameFile(oldPath: string, newPath: string): Promise<SaveResponse> {
    try {
      await invoke('rename_file', { oldPath, newPath });
      return { success: true, filePath: newPath };
    } catch (error: unknown) {
      console.error('Error renaming file:', error);
      const errorMessage = error instanceof Error ? error.message : String(error);
      return { success: false, error: errorMessage };
    }
  },

  // Create an empty file or a folder; rejects when the name is taken
  async createPath(path: string, isDirectory: boolean): Promise<void> {
    await invoke('create_path', { path, isDirectory });
  },

  // Move a file or folder to the Trash / Recycle Bin
  async trashPath(path: string): Promise<void> {
    await invoke('trash_path', { path });
  },

  searchFileTexts(query: TextQuery): Promise<FoundFiles> {
    return invoke('search_file_texts', { query });
  },

  /** Makes `searchFileTexts` return what it has found so far. */
  stopSearchFileTexts(): Promise<void> {
    return invoke('stop_search_file_texts');
  },

  // Read directory entries (via Rust command)
  async readDirectory(path: string, showAllFiles: boolean): Promise<DirEntry[]> {
    try {
      const entries = await invoke<DirEntry[]>('read_directory', {
        path,
        showAllFiles,
      });
      return entries;
    } catch (error: unknown) {
      console.error('Error reading directory:', error);
      return [];
    }
  },

  // Save raw image bytes into `<destDir>/<subdir>/<filename>` (via Rust command,
  // which creates the folder, dedups identical content and suffixes collisions).
  // Returns the written file's path relative to `destDir` (e.g. "images/foo.png").
  // Used when pasting a bitmap from the clipboard.
  async saveImageBytes(
    destDir: string,
    subdir: string,
    filename: string,
    bytes: Uint8Array,
  ): Promise<string> {
    return invoke<string>('save_image_bytes', {
      destDir,
      subdir,
      filename,
      bytes: Array.from(bytes),
    });
  },

  // Copy an existing image file into `<destDir>/<subdir>/`, preserving its name
  // (via Rust command, same dedup/collision handling as saveImageBytes). Returns
  // the copied file's path relative to `destDir`. Used when an image dragged into
  // the editor lives outside the document's own folder.
  async copyImageAsset(srcPath: string, destDir: string, subdir: string): Promise<string> {
    return invoke<string>('copy_image_asset', { srcPath, destDir, subdir });
  },
};
