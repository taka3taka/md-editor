import type { ITheme } from '@xterm/xterm';

/** The colours of the terminal panel. */
export interface TerminalColors {
  /** The screen itself. */
  screen: ITheme & { background: string; foreground: string };
  /** The list of terminals beside it. */
  list: string;
  hover: string;
  active: string;
  line: string;
  /** Between terminals side by side. */
  gap: string;
}

/** Used by every theme that brings no terminal colours of its own. */
export const DEFAULT_TERMINAL: TerminalColors = {
  screen: { background: '#1e1e1e', foreground: '#ffffff' },
  list: '#252526',
  hover: '#2a2d2e',
  active: '#37373d',
  line: '#333333',
  gap: '#444444',
};

/** The "Clear Dark" profile of Terminal.app on macOS, without its transparency. */
export const CLEAR_DARK_TERMINAL: TerminalColors = {
  screen: {
    background: '#212734',
    foreground: '#e6e6e6',
    cursor: '#e6e6e6',
    cursorAccent: '#212734',
    selectionBackground: '#334e5e',
    black: '#35424c',
    red: '#b45648',
    green: '#6caa71',
    yellow: '#c4ac62',
    blue: '#6d96b4',
    magenta: '#bd7bcd',
    cyan: '#7ccbcd',
    white: '#dee5eb',
    brightBlack: '#465c6d',
    brightRed: '#df6c5a',
    brightGreen: '#79be7e',
    brightYellow: '#e5c872',
    brightBlue: '#67b5ed',
    brightMagenta: '#d389e5',
    brightCyan: '#84dde0',
    brightWhite: '#e5eff5',
  },
  list: '#2a3140',
  hover: '#313a4b',
  active: '#3b4659',
  line: '#3a4554',
  gap: '#465c6d',
};
