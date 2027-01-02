import React, { useEffect, useRef, useState } from 'react';
import { Box, useTheme } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { Channel, invoke } from '@tauri-apps/api/core';
import { readText, writeText } from '@tauri-apps/plugin-clipboard-manager';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { WebglAddon } from '@xterm/addon-webgl';
import '@xterm/xterm/css/xterm.css';
import type { AgentSession, TerminalActivity } from '../utils/terminalStore';
import { AGENTS } from '../utils/agents';
import { ActivityMeter, TICK_MS, busyFromTitle, nameFromTitle, sessionFromTitle } from '../utils/terminalActivity';
import { onRemoteFit, onRemoteTyped, unfitRemote } from '../api/remoteApi';
import { getPlatform } from '../utils/platform';
import { DEFAULT_TERMINAL, type TerminalColors } from '../utils/terminalTheme';

interface TerminalViewProps {
  cwd?: string;
  /** Run this agent instead of the shell. */
  agent?: AgentSession;
  /** When something last happened in it, as far as that is known from before. */
  updated?: number;
  /** Told again and again, in milliseconds since 1970, or 0. */
  onUpdated?: (time: number) => void;
  /** Hidden terminals keep running but are not resized. */
  visible: boolean;
  /** The terminal that receives the keyboard. */
  focused: boolean;
  onExit: () => void;
  /** The agent tells the (start of the) id of its conversation. */
  onSession?: (sessionId: string) => void;
  onActivity?: (change: TerminalActivity) => void;
}

// macOS: same look as Terminal.app. Its own "SF Mono Terminal" is private to that
// app; ui-monospace is SF Mono, which has the same glyph widths. xterm.js spaces
// Japanese glyphs out to two cells, so the font itself need not be 1:2. The
// Japanese font is put in front once it is loaded, see loadJapaneseFont.
// Others: BIZ UD Gothic / MS Gothic (Windows built-ins) are exactly 1:2.
const TERMINAL_FONT = getPlatform() === 'mac'
  ? { fontFamily: "ui-monospace, 'Hiragino Sans', monospace", fontSize: 12 }
  : { fontFamily: "'BIZ UDGothic', 'MS Gothic', 'Osaka-Mono', 'Noto Sans Mono CJK JP', monospace", fontSize: 13 };

const WIDE = '\u1100-\u115f\u2e80-\u9fff\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6';
const RUNS = new RegExp(`[${WIDE}]+|[^${WIDE}]+`, 'g');
const WIDE_RUN = new RegExp(`^[${WIDE}]`);

/**
 * macOS: ui-monospace brings its own Japanese fallback, a user interface font
 * that is smaller and heavier than the Hiragino Sans W3 of Terminal.app, and it
 * wins over the families named after it. So name that font for Japanese only.
 */
const JAPANESE_FONT = 'Terminal Japanese';
let japaneseFont: Promise<boolean> | undefined;
const loadJapaneseFont = () => {
  if (getPlatform() !== 'mac' || typeof FontFace === 'undefined') return Promise.resolve(false);
  japaneseFont ??= Promise.all([['HiraginoSans-W3', '400'], ['HiraginoSans-W6', '700']].map(([name, weight]) =>
    new FontFace(JAPANESE_FONT, `local("${name}")`, {
      weight,
      unicodeRange: 'U+2E80-2FFF, U+3000-30FF, U+3190-9FFF, U+F900-FAFF, U+FE30-FE4F, U+FF00-FFEF, U+20000-3FFFF',
    }).load()))
    .then((faces) => {
      faces.forEach((face) => document.fonts.add(face));
      return true;
    }, () => false);
  return japaneseFont;
};

/** Space the text being converted out to two cells per character, as it will be once entered. */
const alignComposition = (host: HTMLElement, cols: number) => {
  const view = host.querySelector<HTMLElement>('.composition-view');
  const screen = host.querySelector<HTMLElement>('.xterm-screen');
  if (!view || !screen) return;
  const spacing = (screen.clientWidth / cols) * 2 - TERMINAL_FONT.fontSize;
  view.replaceChildren(...(view.textContent?.match(RUNS) ?? []).map((run) => {
    const span = document.createElement('span');
    span.textContent = run;
    if (WIDE_RUN.test(run)) span.style.letterSpacing = `${spacing}px`;
    return span;
  }));
};

// While Japanese is being converted, xterm.js lays the text over the cursor and
// draws no cursor of its own. Put one behind the text, as Terminal.app does.
const compositionStyle = ({ background, foreground }: TerminalColors['screen']) => ({
  '& .xterm .composition-view': { background, color: foreground, textDecoration: 'underline' },
  '& .xterm .composition-view::after': {
    content: '""',
    display: 'inline-block',
    width: '2px',
    height: '1.2em',
    verticalAlign: 'text-bottom',
    background: foreground,
    animation: 'terminal-caret 1.2s step-end infinite',
  },
  '@keyframes terminal-caret': { '50%': { opacity: 0 } },
});

/**
 * The key the agents read an image from the clipboard on. It has to be sent
 * as a key because a terminal cannot carry the image itself.
 */
const imagePasteKey = () => (getPlatform() === 'windows' ? '\x1bv' : '\x16');

/** One shell or agent: an xterm.js screen connected to a session on the Rust side. */
const TerminalView: React.FC<TerminalViewProps> = ({ cwd, agent, updated, visible, focused, onExit, onSession, onActivity, onUpdated }) => {
  const { screen } = useTheme().palette.terminal ?? DEFAULT_TERMINAL;
  const { t } = useTranslation();
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<{ term: Terminal; fit: { fit: () => void } } | null>(null);
  /** A phone gave the terminal its size. */
  const [phoneSized, setPhoneSized] = useState(false);
  const [openId, setOpenId] = useState<number | null>(null);
  const onExitRef = useRef(onExit);
  onExitRef.current = onExit;
  const onSessionRef = useRef(onSession);
  onSessionRef.current = onSession;
  const onActivityRef = useRef(onActivity);
  onActivityRef.current = onActivity;
  const onUpdatedRef = useRef(onUpdated);
  onUpdatedRef.current = onUpdated;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const term = new Terminal({
      ...TERMINAL_FONT,
      cursorBlink: true,
      theme: screen,
    });
    const addon = new FitAddon();
    term.loadAddon(addon);
    let phoneSize: [number, number] | null = null;
    const fit = { fit: () => { if (phoneSize) term.resize(...phoneSize); else addon.fit(); } };
    term.open(host);
    fit.fit();
    termRef.current = { term, fit };

    let id: number | null = null;
    let disposed = false;
    void loadJapaneseFont().then((loaded) => {
      if (!loaded || disposed) return;
      term.options.fontFamily = `'${JAPANESE_FONT}', ${TERMINAL_FONT.fontFamily}`;
      if (host.clientHeight > 0) fit.fit();
    });
    /** Somebody is at this computer. */
    const takeBack = () => {
      onActivityRef.current?.({ phone: false });
      if (phoneSize && id !== null) void unfitRemote(id).catch(() => {});
    };
    host.addEventListener('compositionstart', takeBack);
    // Runs after xterm.js has put the text into its view
    const onComposition = () => alignComposition(host, term.cols);
    host.addEventListener('compositionupdate', onComposition);
    // Keys typed while the shell is still starting
    let pending = '';
    const meter = new ActivityMeter();
    let titleBusy: boolean | undefined;
    const send = (data: string) => {
      meter.onInput(performance.now());
      if (id === null) pending += data;
      else void invoke('terminal_write', { id, data }).catch(() => {});
    };

    // Ctrl+C copies when text is selected (otherwise it interrupts), Ctrl+V pastes.
    // Reading fails when the clipboard holds no text, such as a screenshot
    term.attachCustomKeyEventHandler((event) => {
      // A terminal cannot tell Shift+Enter from Enter
      if (agent && event.key === 'Enter' && event.shiftKey) {
        if (event.type === 'keydown') send(AGENTS[agent.kind].lineBreak);
        event.preventDefault();
        return false;
      }
      const modifier = event.ctrlKey || event.metaKey;
      if (event.type !== 'keydown' || !modifier) return true;
      if (event.code === 'KeyC' && term.hasSelection()) {
        void writeText(term.getSelection()).then(() => term.clearSelection());
        event.preventDefault();
        return false;
      }
      if (event.code === 'KeyV') {
        takeBack();
        void readText().catch(() => '').then((text) => {
          if (disposed) return;
          if (text) term.paste(text);
          else send(imagePasteKey());
        });
        event.preventDefault();
        return false;
      }
      return true;
    });

    const channel = new Channel<ArrayBuffer | { exit: number }>();
    channel.onmessage = (message) => {
      if (disposed) return;
      if (message instanceof ArrayBuffer) {
        meter.onOutput();
        term.write(new Uint8Array(message));
        return;
      }
      // Keep a failed agent on screen so the reason can be read
      if (agent && message.exit !== 0) {
        onActivityRef.current?.({ failed: true });
        term.write(`\r\n[${AGENTS[agent.kind].name} exited: ${message.exit}]\r\n`);
      }
      else onExitRef.current();
    };

    term.onData(send);
    term.onKey(takeBack);
    const fitted = onRemoteFit((fittedId, size) => {
      if (disposed || fittedId !== id) return;
      phoneSize = size;
      setPhoneSized(size !== null);
      if (size || host.clientHeight > 0) fit.fit();
    });
    const typed = onRemoteTyped((typedId) => { if (!disposed && typedId === id) onActivityRef.current?.({ phone: true }); });
    term.onResize(({ cols, rows }) => {
      meter.onInput(performance.now());
      if (id !== null && !phoneSize) void invoke('terminal_resize', { id, cols, rows }).catch(() => {});
    });
    term.onTitleChange((title) => {
      titleBusy = busyFromTitle(title);
      if (!agent) return;
      onActivityRef.current?.({ title: nameFromTitle(title) });
      const session = agent.kind === 'codex' && sessionFromTitle(title);
      if (session) onSessionRef.current?.(session);
    });

    invoke<number>('terminal_open', { agent: agent ?? null, cwd: cwd ?? null, updated: updated ?? null, cols: term.cols, rows: term.rows, onOutput: channel })
      .then((opened) => {
        if (disposed) {
          void invoke('terminal_close', { id: opened });
          return;
        }
        id = opened;
        setOpenId(opened);
        onActivityRef.current?.({ id: opened });
        if (pending) send(pending);
        void invoke('terminal_resize', { id, cols: term.cols, rows: term.rows }).catch(() => {});
      })
      .catch((error) => {
        if (disposed) return;
        onActivityRef.current?.({ failed: true });
        term.write(agent?.bot ? t(`bots.${error}`, { defaultValue: String(error) }) : String(error));
      });

    let ticks = 0;
    const watch = setInterval(() => {
      if (id !== null && onUpdatedRef.current && ticks++ % 4 === 0) {
        void invoke<number>('terminal_updated', { id }).then((time) => { if (!disposed) onUpdatedRef.current?.(time); }).catch(() => {});
      }
      const working = meter.tick(performance.now());
      const report = (busy: boolean) => { if (!disposed) onActivityRef.current?.({ busy }); };
      if (agent) report(titleBusy ?? working);
      else if (id !== null) {
        // An agent can also be started by hand in a shell
        void invoke<string>('terminal_foreground', { id })
          .then((foreground) => report(foreground === 'command' || (foreground === 'interactive' && (titleBusy ?? working))))
          .catch(() => {});
      }
    }, TICK_MS);

    return () => {
      disposed = true;
      clearInterval(watch);
      void typed.then((stop) => stop(), () => {});
      void fitted.then((stop) => stop(), () => {});
      host.removeEventListener('compositionupdate', onComposition);
      host.removeEventListener('compositionstart', takeBack);
      if (id !== null) void invoke('terminal_close', { id }).catch(() => {});
      term.dispose();
      termRef.current = null;
    };
    // The folder only matters when the shell starts; later themes are applied below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const host = hostRef.current;
    if (!visible || !host) return;
    // A hidden terminal has no size, so fit again whenever the box changes.
    const observer = new ResizeObserver(() => {
      if (host.clientHeight > 0) termRef.current?.fit.fit();
    });
    observer.observe(host);
    return () => observer.disconnect();
  }, [visible]);

  useEffect(() => {
    if (termRef.current) termRef.current.term.options.theme = screen;
  }, [screen]);

  // The standard renderer lets the browser lay out each line, so lines with
  // Japanese drift away from the table borders. WebGL draws every character at
  // its own cell. Browsers limit the number of WebGL contexts, hence only while
  // visible; without one the standard renderer takes over.
  useEffect(() => {
    const current = termRef.current;
    if (!visible || !current) return;
    let webgl: WebglAddon | null = null;
    const drop = () => {
      // Disposing the terminal has already disposed its addons
      if (termRef.current) webgl?.dispose();
      webgl = null;
    };
    try {
      webgl = new WebglAddon();
      webgl.onContextLoss(() => {
        drop();
        current.fit.fit();
      });
      current.term.loadAddon(webgl);
    } catch {
      drop();
    }
    // The renderers differ slightly in cell width
    if (hostRef.current?.clientHeight) current.fit.fit();
    return drop;
  }, [visible]);

  // For the list on a phone
  const name = agent?.name ?? '';
  const project = agent?.project ?? '';
  const addDirs = agent?.addDirs ?? '';
  const model = agent?.model ?? '';
  const bot = Boolean(agent?.bot);
  useEffect(() => {
    const place = { cwd: cwd ?? '', addDirs: addDirs.split('\n').map((dir) => dir.trim()).filter(Boolean), model, bot };
    if (openId !== null) void invoke('terminal_label', { id: openId, name, project, place }).catch(() => {});
  }, [openId, name, project, cwd, addDirs, model, bot]);

  useEffect(() => {
    if (focused) termRef.current?.term.focus();
  }, [focused]);

  return (
    <>
      <Box ref={hostRef} sx={{ position: 'absolute', inset: '4px 0 0 8px', ...compositionStyle(screen) }} />
      {phoneSized && (
        <Box role="status" sx={{ position: 'absolute', top: 8, right: 16, px: 1, py: 0.5, fontSize: '0.75rem', borderRadius: '4px', bgcolor: 'primary.main', color: 'primary.contrastText', pointerEvents: 'none' }}>
          {t('terminal.phoneSize')}
        </Box>
      )}
    </>
  );
};

export default TerminalView;
