import { act, render } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ThemeProvider } from '@mui/material';
import { getThemeByName } from '../../themes';
import { invoke } from '@tauri-apps/api/core';
import { readText } from '@tauri-apps/plugin-clipboard-manager';
import TerminalView from '../TerminalView';
import { agentOptionsOf } from '../../utils/terminalStore';
import type { AgentKind } from '../../utils/agents';

type KeyHandler = (event: KeyboardEvent) => boolean;
// The font is chosen when the module loads
vi.hoisted(() => { Object.defineProperty(window.navigator, 'userAgent', { configurable: true, get: () => 'Macintosh' }); });
const term = vi.hoisted(() => ({
  keyHandler: null as unknown,
  setTitle: (_title: string) => {},
  resize: (_size: { cols: number; rows: number }) => {},
  key: () => {},
  phoneTyped: (_event: { payload: number }) => {},
  phoneFits: (_event: { payload: [number, [number, number] | null] }) => {},
  setSize: vi.fn(),
  paste: vi.fn(),
  loadAddon: vi.fn(),
  fit: vi.fn(),
  webgl: [] as { dispose: ReturnType<typeof vi.fn>; loseContext: () => void }[],
  webglFails: false,
  options: {} as { fontFamily?: string; theme?: { background: string } },
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(() => Promise.resolve(7)), Channel: class {} }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, handler: never) => {
    if (name === 'remote-fit') term.phoneFits = handler;
    else term.phoneTyped = handler;
    return Promise.resolve(() => {});
  },
}));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ readText: vi.fn(), writeText: vi.fn() }));
vi.mock('@xterm/addon-fit', () => ({ FitAddon: class { fit = term.fit; } }));
vi.mock('@xterm/addon-webgl', () => ({
  WebglAddon: class {
    dispose = vi.fn();
    loseContext = () => {};
    constructor() {
      if (term.webglFails) throw new Error('WebGL2 not supported');
      term.webgl.push(this);
    }
    onContextLoss(listener: () => void) { this.loseContext = listener; }
  },
}));
vi.mock('@xterm/xterm', () => ({
  Terminal: class {
    cols = 80;
    rows = 24;
    options = term.options;
    paste = term.paste;
    resize = (cols: number, rows: number) => { term.setSize(cols, rows); term.resize({ cols, rows }); };
    loadAddon = term.loadAddon;
    open(host: HTMLElement) {
      host.innerHTML = '<div class="xterm-screen"></div><textarea></textarea><div class="composition-view"></div>';
      Object.defineProperty(host.firstChild, 'clientWidth', { value: 80 * 7 });
    }
    focus() {}
    write() {}
    dispose() {}
    onData() {}
    onKey(listener: () => void) { term.key = listener; }
    onTitleChange(listener: (title: string) => void) { term.setTitle = listener; }
    onResize(listener: (size: { cols: number; rows: number }) => void) { term.resize = listener; }
    hasSelection() { return false; }
    attachCustomKeyEventHandler(handler: KeyHandler) { term.keyHandler = handler; }
  },
}));

const view = (visible = true) => <TerminalView visible={visible} focused={false} onExit={() => {}} />;
const press = (init: { metaKey?: boolean; ctrlKey?: boolean; shiftKey?: boolean; code?: string; key?: string }) =>
  act(async () => { (term.keyHandler as KeyHandler)(new KeyboardEvent('keydown', { code: 'KeyV', ...init })); });
const written = () => vi.mocked(invoke).mock.calls.filter(([command]) => command === 'terminal_write').map(([, args]) => args);

beforeEach(() => {
  vi.clearAllMocks();
  term.webgl.length = 0;
  term.webglFails = false;
  delete term.options.fontFamily;
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue('Macintosh');
});

describe('TerminalView paste', () => {
  it.each([{ metaKey: true }, { ctrlKey: true }])('pastes text with %o', async (modifier) => {
    vi.mocked(readText).mockResolvedValue('abc');
    await act(async () => { render(view()); });
    await press(modifier);
    expect(term.paste).toHaveBeenCalledWith('abc');
    expect(written()).toEqual([]);
  });

  it.each([{ metaKey: true }, { ctrlKey: true }])('hands an image to the program with %o', async (modifier) => {
    vi.mocked(readText).mockRejectedValue('The clipboard contents were not available');
    await act(async () => { render(view()); });
    await press(modifier);
    expect(term.paste).not.toHaveBeenCalled();
    expect(written()).toEqual([{ id: 7, data: '\x16' }]);
  });

  it('uses the key Claude Code listens to on Windows', async () => {
    vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue('Windows NT 10.0');
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('Win32');
    vi.mocked(readText).mockRejectedValue('none');
    await act(async () => { render(view()); });
    await press({ ctrlKey: true });
    expect(written()).toEqual([{ id: 7, data: '\x1bv' }]);
  });
});

describe('TerminalView renderer', () => {
  it('draws with WebGL only while it is visible', async () => {
    const { rerender } = render(view());
    expect(term.webgl).toHaveLength(1);
    rerender(view(false));
    expect(term.webgl[0].dispose).toHaveBeenCalledOnce();
    rerender(view());
    expect(term.webgl).toHaveLength(2);
    await act(async () => {});
  });

  it('goes back to the standard renderer when WebGL is lost or missing', async () => {
    const { rerender } = render(view());
    term.webgl[0].loseContext();
    expect(term.webgl[0].dispose).toHaveBeenCalledOnce();
    rerender(view(false));
    expect(term.webgl[0].dispose).toHaveBeenCalledOnce();
    term.webglFails = true;
    expect(() => rerender(view())).not.toThrow();
    await act(async () => {});
  });
});

describe('TerminalView agents', () => {
  const agent = (kind: AgentKind) => ({ ...agentOptionsOf({ key: 1 }), kind, uid: 'u', sessionId: '' });

  it.each([['claude', '\x1b\r'], ['codex', '\n'], ['gemini', '\n']] as const)('breaks the line in %s with Shift+Enter', async (kind, data) => {
    await act(async () => { render(<TerminalView agent={agent(kind)} visible focused={false} onExit={() => {}} />); });
    await press({ code: 'Enter', key: 'Enter', shiftKey: true });
    expect(written()).toEqual([{ id: 7, data }]);
  });

  it('learns the conversation of Codex from the title', async () => {
    const onSession = vi.fn();
    await act(async () => { render(<TerminalView agent={agent('codex')} visible focused={false} onExit={() => {}} onSession={onSession} />); });
    term.setTitle('ai-nina');
    term.setTitle('01a2b42e-c301-7e71-924c-009dd...');
    expect(onSession.mock.calls).toEqual([['01a2b42e-c301-7e71-924c-009dd']]);
  });
});

describe('TerminalView Japanese', () => {
  it('spaces the text being converted out to two cells per character', async () => {
    const { container } = render(view());
    await act(async () => {});
    const text = container.querySelector('.composition-view')!;
    text.textContent = 'にほn';
    container.querySelector('textarea')!.dispatchEvent(new Event('compositionupdate', { bubbles: true }));
    expect(text.textContent).toBe('にほn');
    // Two cells of 7px less the 12px of the character
    expect([...text.children].map((span) => (span as HTMLElement).style.letterSpacing)).toEqual(['2px', '']);
  });

  it('puts the font of Terminal.app in front for Japanese', async () => {
    vi.stubGlobal('FontFace', class { constructor(public family: string) {} load() { return Promise.resolve(this); } });
    Object.defineProperty(document, 'fonts', { configurable: true, value: { add: vi.fn() } });
    await act(async () => { render(view()); });
    expect(term.options.fontFamily).toMatch(/^'Terminal Japanese', ui-monospace/);
  });
});

describe('TerminalView colours', () => {
  it('follows the theme without starting the terminal again', async () => {
    const themed = (name: string) => <ThemeProvider theme={getThemeByName(name)}>{view()}</ThemeProvider>;
    const { rerender } = render(themed('dark'));
    expect(term.options.theme?.background).toBe('#1e1e1e');
    rerender(themed('clear-dark'));
    expect(term.options.theme?.background).toBe('#212734');
    await act(async () => {});
    expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'terminal_open')).toHaveLength(1);
  });
});

it('tells the program in the terminal when its size changes', async () => {
  await act(async () => { render(view()); });
  vi.mocked(invoke).mockClear();
  term.resize({ cols: 124, rows: 60 });
  expect(invoke).toHaveBeenCalledWith('terminal_resize', { id: 7, cols: 124, rows: 60 });
});

describe('TerminalView and phones', () => {
  it('marks the terminal a phone typed into until a key is pressed here', async () => {
    const onActivity = vi.fn();
    await act(async () => { render(<TerminalView visible focused={false} onExit={() => {}} onActivity={onActivity} />); });
    term.phoneTyped({ payload: 8 });
    expect(onActivity).not.toHaveBeenCalledWith({ phone: true });
    term.phoneTyped({ payload: 7 });
    expect(onActivity).toHaveBeenLastCalledWith({ phone: true });
    term.key();
    expect(onActivity).toHaveBeenLastCalledWith({ phone: false });
  });

  it('takes the size of a phone until a key is pressed here', async () => {
    const { queryByRole } = render(view());
    await act(async () => {});
    vi.mocked(invoke).mockClear();
    await act(async () => { term.phoneFits({ payload: [8, [50, 30]] }); });
    expect(term.setSize).not.toHaveBeenCalled();
    await act(async () => { term.phoneFits({ payload: [7, [50, 30]] }); });
    expect(term.setSize).toHaveBeenCalledWith(50, 30);
    // It is not the size this window would give it
    expect(invoke).not.toHaveBeenCalledWith('terminal_resize', expect.anything());
    expect(queryByRole('status')).toBeInTheDocument();
    term.key();
    expect(invoke).toHaveBeenCalledWith('remote_unfit', { id: 7 });
    await act(async () => { term.phoneFits({ payload: [7, null] }); });
    expect(queryByRole('status')).toBeNull();
  });
});
