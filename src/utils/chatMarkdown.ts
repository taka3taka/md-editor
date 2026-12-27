import DOMPurify from 'dompurify';
import { Marked } from 'marked';
import { fixCjkEmphasis, stripCjkEmphasisMarker } from './cjkEmphasis';

const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

const marked = new Marked({
  gfm: true,
  breaks: true,
  renderer: {
    // Tags an agent wrote are part of what it said
    html: ({ text }) => escape(text),
    // Loading a picture would tell its server that the conversation is being read
    image: ({ href, text }) => `<a href="${escape(href)}">${escape(text || href)}</a>`,
  },
});

/** What an agent said, as HTML that neither runs nor loads anything. */
export const chatToHtml = (text: string): string =>
  DOMPurify.sanitize(stripCjkEmphasisMarker(marked.parse(fixCjkEmphasis(text), { async: false })), {
    USE_PROFILES: { html: true },
    FORBID_TAGS: ['img', 'picture', 'video', 'audio', 'source', 'iframe', 'form', 'style', 'link'],
    FORBID_ATTR: ['style', 'background', 'srcset'],
  });
