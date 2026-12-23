// 社内版: 自動更新は無効（本家のリリースで上書きされないようにする）
import type { Update } from '@tauri-apps/plugin-updater';

export interface UpdateInfo {
  available: boolean;
  version?: string;
  body?: string;
  date?: string;
}

export interface DownloadProgress {
  contentLength?: number;
  downloaded: number;
}

export const updaterApi = {
  async checkForUpdate(): Promise<{ info: UpdateInfo; update: Update | null }> {
    return { info: { available: false }, update: null };
  },

  async downloadAndInstall(_update: Update, _onProgress?: (progress: DownloadProgress) => void): Promise<void> {
    throw new Error('Auto update is disabled in this build');
  },
};
