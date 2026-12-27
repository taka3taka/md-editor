import { describe, expect, it } from 'vitest';
import { chatToHtml } from '../chatMarkdown';

describe('chatToHtml', () => {
  it('formats what an agent said', () => {
    expect(chatToHtml('**a** `b`\n\n| x |\n|---|\n| 1 |')).toMatch(/<strong>a<\/strong> <code>b<\/code>[\s\S]*<td>1<\/td>/);
  });

  it('neither runs nor loads anything', () => {
    const html = chatToHtml('![p](https://x.test/p.png) <img src="https://x.test/q.png" onerror="a()"><script>a()</script>\n\n[l](javascript:a())');
    const box = document.createElement('div');
    box.innerHTML = html;
    expect(box.querySelector('img, script, [onerror], [src]')).toBeNull();
    expect([...box.querySelectorAll('a')].map((a) => a.getAttribute('href'))).toEqual(['https://x.test/p.png', null]);
    expect(box.textContent).toContain('<script>');
  });
});
