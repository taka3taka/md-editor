import React, { useEffect, useRef } from 'react';
import { Box } from '@mui/material';
import { Channel, invoke } from '@tauri-apps/api/core';
import { readText, writeText } from '@tauri-apps/plugin-clipboard-manager';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import '@xterm/xterm/css/xterm.css';
import type { ClaudeSession } from '../utils/terminalStore';

interface TerminalViewProps {
  cwd?: string;
  /** Run Claude Code instead of the shell. */
  claude?: ClaudeSession;
  /** Hidden terminals keep running but are not resized. */
  visible: boolean;
  /** The terminal that receives the keyboard. */
  focused: boolean;
  onExit: () => void;
}

/** One shell or Claude Code: an xterm.js screen connected to a session on the Rust side. */
const TerminalView: React.FC<TerminalViewProps> = ({ cwd, claude, visible, focused, onExit }) => {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<{ term: Terminal; fit: FitAddon } | null>(null);
  const onExitRef = useRef(onExit);
  onExitRef.current = onExit;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const term = new Terminal({
      // Latin:Japanese width must be exactly 1:2 or the cursor drifts left of
      // Japanese text. BIZ UD Gothic / MS Gothic (Windows built-ins) satisfy this;
      // Cascadia/Consolas do not.
      fontFamily: "'BIZ UDGothic', 'MS Gothic', 'Osaka-Mono', 'Noto Sans Mono CJK JP', monospace",
      fontSize: 13,
      cursorBlink: true,
      theme: { background: '#1e1e1e' },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
    fit.fit();
    termRef.current = { term, fit };

    let id: number | null = null;
    let disposed = false;
    // Keys typed while the shell is still starting
    let pending = '';
    const send = (data: string) => {
      if (id === null) pending += data;
      else void invoke('terminal_write', { id, data }).catch(() => {});
    };

    // Ctrl+C copies when text is selected (otherwise it interrupts), Ctrl+V pastes
    term.attachCustomKeyEventHandler((event) => {
      // Claude Code takes Esc+Enter as a line break
      if (claude && event.key === 'Enter' && event.shiftKey) {
        if (event.type === 'keydown') send('\x1b\r');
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
        void readText().then((text) => { if (text) term.paste(text); });
        event.preventDefault();
        return false;
      }
      return true;
    });

    const channel = new Channel<ArrayBuffer | { exit: number }>();
    channel.onmessage = (message) => {
      if (disposed) return;
      if (message instanceof ArrayBuffer) {
        term.write(new Uint8Array(message));
        return;
      }
      // Keep a failed Claude Code on screen so the reason can be read
      if (claude && message.exit !== 0) term.write(`\r\n[claude exited: ${message.exit}]\r\n`);
      else onExitRef.current();
    };

    term.onData(send);
    term.onResize(({ cols, rows }) => {
      if (id !== null) void invoke('terminal_resize', { id, cols, rows }).catch(() => {});
    });

    invoke<number>('terminal_open', { claude: claude ?? null, cwd: cwd ?? null, cols: term.cols, rows: term.rows, onOutput: channel })
      .then((opened) => {
        if (disposed) {
          void invoke('terminal_close', { id: opened });
          return;
        }
        id = opened;
        if (pending) send(pending);
        void invoke('terminal_resize', { id, cols: term.cols, rows: term.rows }).catch(() => {});
      })
      .catch((error) => term.write(String(error)));

    return () => {
      disposed = true;
      if (id !== null) void invoke('terminal_close', { id }).catch(() => {});
      term.dispose();
      termRef.current = null;
    };
    // The folder only matters when the shell starts.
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
    if (focused) termRef.current?.term.focus();
  }, [focused]);

  return <Box ref={hostRef} sx={{ position: 'absolute', inset: '4px 0 0 8px' }} />;
};

export default TerminalView;
