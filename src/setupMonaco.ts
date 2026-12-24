// Bundle Monaco locally instead of letting @monaco-editor/react fetch it from
// the jsDelivr CDN at runtime (the loader's default `vs` path).
//
// Why this matters:
//  - Bokuchi is an offline-first editor; a runtime CDN dependency breaks the
//    core concept (no editor without a network connection).
//  - It is also a security issue: the editor — running with the app's IPC and
//    filesystem privileges — would execute third-party code fetched at launch,
//    and it blocks adopting a strict Content-Security-Policy (`script-src 'self'`).
//
// Importing the package and handing the instance to `loader.config({ monaco })`
// makes Vite bundle Monaco into the app, so it is served from `'self'` and works
// fully offline.
import * as monaco from 'monaco-editor';
import { loader } from '@monaco-editor/react';
// Vite bundles these workers locally (no CDN). The language workers back the
// JSON / CSS / HTML / JavaScript / TypeScript editing modes.
import EditorWorker from 'monaco-editor/editor/editor.worker.js?worker';
import JsonWorker from 'monaco-editor/language/json/json.worker.js?worker';
import CssWorker from 'monaco-editor/language/css/css.worker.js?worker';
import HtmlWorker from 'monaco-editor/language/html/html.worker.js?worker';
import TsWorker from 'monaco-editor/language/typescript/ts.worker.js?worker';

(self as unknown as { MonacoEnvironment: monaco.Environment }).MonacoEnvironment = {
  getWorker: (_workerId: string, label: string) => {
    if (label === 'json') return new JsonWorker();
    if (label === 'css' || label === 'scss' || label === 'less') return new CssWorker();
    if (label === 'html') return new HtmlWorker();
    if (label === 'typescript' || label === 'javascript') return new TsWorker();
    return new EditorWorker();
  },
};

// Single files are edited without their project, so type and import errors
// would be noise. Syntax errors are still reported.
for (const defaults of [monaco.typescript?.typescriptDefaults, monaco.typescript?.javascriptDefaults]) {
  defaults?.setDiagnosticsOptions({ noSemanticValidation: true });
}

// The AMD/CDN loader used to expose Monaco as `window.monaco`; editorSync and the
// Editor onMount fallback still read that global, so preserve the contract.
(window as unknown as { monaco: typeof monaco }).monaco = monaco;

// Point @monaco-editor/react at the bundled instance so it never calls the CDN.
loader.config({ monaco });
