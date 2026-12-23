import { describe, it, expect } from 'vitest';
import { updaterApi } from '../updaterApi';

// 社内版: 自動更新は無効
describe('updaterApi (auto update disabled)', () => {
  it('never reports an available update', async () => {
    await expect(updaterApi.checkForUpdate()).resolves.toEqual({ info: { available: false }, update: null });
  });

  it('refuses to download and install', async () => {
    await expect(updaterApi.downloadAndInstall({} as never)).rejects.toThrow('disabled');
  });
});
