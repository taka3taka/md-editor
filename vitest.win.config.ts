// Windows で EMFILE を避ける設定（アイコン集を事前にまとめる）: npx vitest run -c vitest.win.config.ts
import { defineConfig, mergeConfig } from 'vitest/config';
import base from './vitest.config';

export default mergeConfig(base, defineConfig({
  test: { deps: { optimizer: { client: { enabled: true, include: ['@mui/icons-material'] } } } },
}));
