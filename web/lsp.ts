import { Compartment, EditorState, StateEffect } from '@codemirror/state';
import { setDiagnosticsEffect } from '@codemirror/lint';
import { LSPClient, LSPPlugin, serverDiagnostics, signatureHelp, type Transport } from '@codemirror/lsp-client';
import { closeHoverTooltips, type EditorView } from '@codemirror/view';
import { cppLanguage } from '@codemirror/lang-cpp';
import DOMPurify from 'dompurify';
import type { Language } from './types.ts';
import type { Locale } from './locale.ts';
import { documentHighlights } from './document-highlight.ts';
import { scopeCompletion } from './scope-completion.ts';
import { documentReferences } from './references.ts';
import { semanticTokens } from './semantic-tokens.ts';
import { sourceHover } from './hover.ts';

const documentURIs: Record<Language, string> = { c: 'file:///wasmcc/main.c', cpp: 'file:///wasmcc/main.cpp' };

export function attachLanguageServer(view: EditorView, language: Language, locale: Locale) {
  const configuration = new Compartment();
  view.dispatch({ effects: StateEffect.appendConfig.of(configuration.of([])) });
  let session = startSession(view, language, locale, configuration);
  let destroyed = false;
  return {
    configure(nextLanguage: Language, nextLocale: Locale) {
      if (destroyed || (nextLanguage === language && nextLocale === locale)) return;
      session.destroy();
      language = nextLanguage; locale = nextLocale;
      session = startSession(view, language, locale, configuration);
    },
    destroy() {
      if (destroyed) return;
      destroyed = true;
      session.destroy();
    },
  };
}

function startSession(view: EditorView, language: Language, locale: Locale, configuration: Compartment) {
  const pluginConfiguration = new Compartment();
  const handlers = new Set<(message: string) => void>();
  let worker: Worker | undefined;
  let stopped = false;
  const completion = scopeCompletion(() => !stopped);
  const references = documentReferences(() => !stopped, locale);
  const hover = sourceHover(() => !stopped);
  const client = new LSPClient({
    rootUri: 'file:///wasmcc/',
    initializationOptions: { locale },
    timeout: 10000,
    sanitizeHTML: html => DOMPurify.sanitize(html, { USE_PROFILES: { html: true } }),
    highlightLanguage: name => name === 'cpp' || name === 'c++' || name === 'c' ? cppLanguage : null,
    extensions: [serverDiagnostics(), hover, documentHighlights, semanticTokens, signatureHelp()],
    notificationHandlers: {
      'textDocument/publishDiagnostics': (client, params) => {
        const file = client.workspace.getFile(params.uri);
        const editor = file?.getView();
        const plugin = editor && LSPPlugin.get(editor);
        // The official diagnostics extension checks versions but otherwise maps
        // old diagnostics through pending edits. Never mark unsynchronized text.
        return !file || params.version !== file.version || !plugin || !plugin.unsyncedChanges.empty;
      },
    },
  });

  view.dispatch({ effects: configuration.reconfigure([
    pluginConfiguration.of([]),
    completion.extension,
    references.extension,
    EditorState.transactionExtender.of((transaction) => transaction.docChanged
      ? { effects: setDiagnosticsEffect.of([]) }
      : null),
  ]) });

  function stop() {
    if (stopped) return;
    stopped = true;
    completion.close(view);
    references.close(view);
    view.dispatch({ effects: [configuration.reconfigure([]), setDiagnosticsEffect.of([]), closeHoverTooltips] });
    client.disconnect();
    handlers.clear();
    if (worker) {
      worker.onmessage = null;
      worker.onerror = null;
      worker.onmessageerror = null;
      worker.terminate();
      worker = undefined;
    }
  }

  try {
    worker = new Worker(new URL('./lsp-worker.ts', import.meta.url), { type: 'module' });
    const transport: Transport = {
      send(message) {
        // The client may have queued didClose before this session was stopped.
        worker?.postMessage(message);
      },
      subscribe(handler) { handlers.add(handler); },
      unsubscribe(handler) { handlers.delete(handler); },
    };
    worker.onmessage = ({ data }: MessageEvent<unknown>) => {
      try {
        if (typeof data !== 'string') { stop(); return; }
        for (const handler of handlers) handler(data);
      } catch { stop(); }
    };
    worker.onerror = (event) => { event.preventDefault(); stop(); };
    worker.onmessageerror = stop;
    client.connect(transport);
    void client.initializing.then(() => {
      if (stopped) return;
      // Installing after initialization avoids pending didOpen notifications if
      // Wasm loading fails, and opens the latest local text, not a startup snapshot.
      view.dispatch({ effects: pluginConfiguration.reconfigure(client.plugin(documentURIs[language], language)) });
    }).catch(stop);
  } catch { stop(); }

  return { destroy: stop };
}
