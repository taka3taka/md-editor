import { convertFileSrc } from '@tauri-apps/api/core';
import { decodeImageSrc, dirnameOf, resolveRelativePath } from './imagePathResolver';

/**
 * Make an HTML document's local references work inside the sandboxed preview,
 * which has no base folder of its own: images become asset-protocol URLs and
 * linked stylesheets are inlined (the app's CSP does not load them by URL).
 */

/** Absolute path for a relative reference, or null to leave the value alone. */
const localPath = (baseDir: string, ref: string): string | null => {
  const value = ref.trim();
  // Scheme (http:, data:, ...), protocol-relative, site-root and in-page links.
  // Drive letters are not matched: a scheme has at least two characters.
  if (!value || /^([a-z][a-z0-9+.-]+:|[#/\\])/i.test(value)) return null;
  const path = decodeImageSrc(value.split(/[?#]/)[0]);
  return /^[a-z]:/i.test(path) ? path : resolveRelativePath(baseDir, path);
};

const assetUrl = (baseDir: string, ref: string): string => {
  const path = localPath(baseDir, ref);
  return path ? convertFileSrc(path) : ref;
};

const rewriteCssUrls = (css: string, baseDir: string): string =>
  css.replace(/url\(\s*(["']?)([^"')]+)\1\s*\)/gi, (match, _quote, ref) => {
    const path = localPath(baseDir, ref);
    return path ? `url("${convertFileSrc(path)}")` : match;
  });

const rewriteSrcset = (srcset: string, baseDir: string): string =>
  srcset
    .split(',')
    .map((candidate) => {
      const [ref, ...descriptor] = candidate.trim().split(/\s+/);
      return [assetUrl(baseDir, ref), ...descriptor].join(' ');
    })
    .join(', ');

export async function inlineHtmlAssets(
  html: string,
  filePath: string,
  readText: (path: string) => Promise<string>,
): Promise<string> {
  const baseDir = dirnameOf(filePath);
  // DOMParser builds an inert document: nothing loads or runs while editing it.
  const doc = new DOMParser().parseFromString(html, 'text/html');

  const rewrite = (selector: string, attribute: string, convert: (value: string, dir: string) => string) => {
    doc.querySelectorAll(selector).forEach((element) => {
      const value = element.getAttribute(attribute);
      if (value && !(value.startsWith('data:') && attribute === 'srcset')) {
        element.setAttribute(attribute, convert(value, baseDir));
      }
    });
  };
  const asUrl = (value: string, dir: string) => assetUrl(dir, value);
  rewrite('img[src], source[src], input[type="image"][src], audio[src], video[src]', 'src', asUrl);
  rewrite('video[poster]', 'poster', asUrl);
  rewrite('img[srcset], source[srcset]', 'srcset', rewriteSrcset);
  rewrite('image[href]', 'href', asUrl);
  rewrite('[style]', 'style', rewriteCssUrls);
  doc.querySelectorAll('style').forEach((style) => {
    style.textContent = rewriteCssUrls(style.textContent ?? '', baseDir);
  });

  for (const link of Array.from(doc.querySelectorAll('link[rel~="stylesheet"][href]'))) {
    const path = localPath(baseDir, link.getAttribute('href') ?? '');
    if (!path || !path.toLowerCase().endsWith('.css')) continue;
    try {
      const style = doc.createElement('style');
      const media = link.getAttribute('media');
      if (media) style.setAttribute('media', media);
      style.textContent = rewriteCssUrls(await readText(path), dirnameOf(path));
      link.replaceWith(style);
    } catch (error) {
      console.warn('[HtmlPreview] Failed to read stylesheet:', path, error);
    }
  }

  const doctype = doc.doctype ? `<!DOCTYPE ${doc.doctype.name}>\n` : '';
  return doctype + doc.documentElement.outerHTML;
}
