import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
}));

import { inlineHtmlAssets } from '../htmlAssets';

const page = 'C:\\site\\docs\\page.html';

describe('inlineHtmlAssets', () => {
  it('rewrites relative images and leaves remote and data URLs', async () => {
    const out = await inlineHtmlAssets(
      '<!DOCTYPE html><img src="../img/a%20b.png?v=1"><img src="https://x/y.png"><img src="data:image/png;base64,AA=="><img srcset="s.png 1x, l.png 2x">',
      page,
      vi.fn(),
    );
    expect(out).toContain('<!DOCTYPE html>');
    expect(out).toContain('src="asset://C:/site/img/a b.png"');
    expect(out).toContain('src="https://x/y.png"');
    expect(out).toContain('src="data:image/png;base64,AA=="');
    expect(out).toContain('asset://C:/site/docs/s.png 1x, asset://C:/site/docs/l.png 2x');
  });

  it('inlines linked CSS and resolves url() from the CSS folder', async () => {
    const readText = vi.fn().mockResolvedValue('body{background:url(bg.png)}');
    const out = await inlineHtmlAssets('<link rel="stylesheet" href="css/main.css">', page, readText);
    expect(readText).toHaveBeenCalledWith('C:/site/docs/css/main.css');
    expect(out).toContain('url("asset://C:/site/docs/css/bg.png")');
    expect(out).not.toContain('<link');
  });

  it('reads only .css files and keeps the link when reading fails', async () => {
    const readText = vi.fn().mockRejectedValue(new Error('no'));
    const out = await inlineHtmlAssets(
      '<link rel="stylesheet" href="secret.txt"><link rel="stylesheet" href="gone.css">',
      page,
      readText,
    );
    expect(readText).toHaveBeenCalledTimes(1);
    expect(out).toContain('href="gone.css"');
  });

  it('does not take kept pictures after a refresh', async () => {
    const html = '<img src="a.png"><p style="background:url(b.png)"></p><img src="https://x.test/c.png">';
    const before = await inlineHtmlAssets(html, page, async () => '');
    const after = await inlineHtmlAssets(html, page, async () => '', 2);
    expect(before).not.toContain('?v=');
    expect(after.match(/\?v=2/g)).toHaveLength(2);
    expect(after).toContain('https://x.test/c.png"');
  });
});
