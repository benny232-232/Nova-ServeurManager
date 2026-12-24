import { useCallback, useEffect, useRef, useState } from 'react';
import Editor, { type OnMount } from '@monaco-editor/react';
import { AlertCircle, AlertTriangle, FileCode2, Info, Lock } from 'lucide-react';
import { aiApi, type AiDiagnostic } from '../services/ai';
import { cn } from '../components/ui';
import { aiMonacoTheme, configureAiMonaco, monaco, monacoLanguageFor } from './monaco';

export interface EditorTab {
  path: string;
  content: string;
  saved: string;
  language: string;
  readOnly?: boolean;
}

interface AiCodeEditorProps {
  projectId: string;
  tab: EditorTab | null;
  readOnly: boolean;
  onChange: (path: string, content: string) => void;
  onSave: () => void;
  onDiagnostics?: (diagnostics: AiDiagnostic[]) => void;
}

export function AiCodeEditor({ projectId, tab, readOnly, onChange, onSave, onDiagnostics }: AiCodeEditorProps) {
  const editorRef = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const cursorListenerRef = useRef<monaco.IDisposable | null>(null);
  const onSaveRef = useRef(onSave);
  onSaveRef.current = onSave;
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const onDiagnosticsRef = useRef(onDiagnostics);
  onDiagnosticsRef.current = onDiagnostics;
  const [position, setPosition] = useState({ line: 1, column: 1 });
  const [diagnostics, setDiagnostics] = useState<AiDiagnostic[]>([]);
  const [ruffAvailable, setRuffAvailable] = useState<boolean | null>(null);
  const [analyzing, setAnalyzing] = useState(false);

  configureAiMonaco();

  const applyMarkers = useCallback((model: monaco.editor.ITextModel | null, items: AiDiagnostic[]) => {
    if (!model) return;
    const markers: monaco.editor.IMarkerData[] = items.slice(0, 200).map((item) => {
      const lineCount = model.getLineCount();
      const startLine = Math.min(Math.max(1, item.line || 1), lineCount);
      const endLine = Math.min(Math.max(startLine, item.end_line || startLine), lineCount);
      const startColumn = Math.min(Math.max(1, item.column || 1), model.getLineMaxColumn(startLine));
      const endColumn =
        endLine === startLine
          ? Math.min(Math.max(startColumn + 1, item.end_column || startColumn + 1), model.getLineMaxColumn(startLine))
          : Math.min(Math.max(1, item.end_column || 1), model.getLineMaxColumn(endLine));
      const severity =
        item.severity === 'error'
          ? monaco.MarkerSeverity.Error
          : item.severity === 'warning'
            ? monaco.MarkerSeverity.Warning
            : monaco.MarkerSeverity.Info;
      return {
        startLineNumber: startLine,
        startColumn,
        endLineNumber: endLine,
        endColumn,
        message: `${item.message}${item.code ? ` [${item.code}]` : ''}`,
        severity,
        source: item.source === 'ruff' ? 'Ruff' : 'Python',
        code: item.code,
      };
    });
    monaco.editor.setModelMarkers(model, 'nova-ai', markers);
  }, []);

  const handleMount: OnMount = (editor, monacoInstance) => {
    editorRef.current = editor;
    cursorListenerRef.current?.dispose();
    cursorListenerRef.current = editor.onDidChangeCursorPosition((event) => {
      setPosition({ line: event.position.lineNumber, column: event.position.column });
    });
    editor.addCommand(monacoInstance.KeyMod.CtrlCmd | monacoInstance.KeyCode.KeyS, () => {
      onSaveRef.current();
    });
    editor.focus();
  };

  useEffect(() => {
    return () => {
      cursorListenerRef.current?.dispose();
      cursorListenerRef.current = null;
    };
  }, []);

  // Analyse Python (Ruff côté serveur, avec repli syntaxe) avec délai anti-rebond.
  useEffect(() => {
    const model = editorRef.current?.getModel() ?? null;
    if (!tab) {
      setDiagnostics([]);
      setRuffAvailable(null);
      return;
    }
    if (!tab.path.endsWith('.py')) {
      setDiagnostics([]);
      setRuffAvailable(null);
      applyMarkers(model ?? monaco.editor.getModels().find((m) => m.uri.path.endsWith(`/${tab.path}`)) ?? null, []);
      onDiagnosticsRef.current?.([]);
      return;
    }
    let cancelled = false;
    setAnalyzing(true);
    const timer = window.setTimeout(async () => {
      try {
        const response = await aiApi.diagnostics(projectId, tab.path, tab.content);
        if (cancelled) return;
        setDiagnostics(response.diagnostics);
        setRuffAvailable(response.ruff !== false);
        onDiagnosticsRef.current?.(response.diagnostics);
        const activeModel = editorRef.current?.getModel() ?? null;
        if (activeModel && activeModel.uri.path.endsWith(tab.path)) {
          applyMarkers(activeModel, response.diagnostics);
        }
      } catch {
        if (!cancelled) {
          setDiagnostics([]);
          setRuffAvailable(null);
        }
      } finally {
        if (!cancelled) setAnalyzing(false);
      }
    }, 650);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [projectId, tab?.path, tab?.content, applyMarkers]);

  // À la fermeture d'un onglet, retire ses marqueurs du modèle Monaco.
  useEffect(() => {
    return () => {
      const current = editorRef.current?.getModel();
      if (current) monaco.editor.setModelMarkers(current, 'nova-ai', []);
    };
  }, [tab?.path]);

  if (!tab) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 bg-input px-6 text-center">
        <span className="flex h-14 w-14 items-center justify-center rounded-2xl border border-border bg-card/70 text-primary">
          <FileCode2 size={24} />
        </span>
        <p className="text-sm font-semibold text-text">Aucun fichier ouvert</p>
        <p className="max-w-sm text-xs leading-relaxed text-muted">
          Choisissez un fichier dans l'explorateur à gauche, ou créez un nouveau script Python pour commencer à développer NOVA.
        </p>
      </div>
    );
  }

  const errors = diagnostics.filter((d) => d.severity === 'error');
  const warnings = diagnostics.filter((d) => d.severity === 'warning');
  const infos = diagnostics.filter((d) => d.severity !== 'error' && d.severity !== 'warning');
  const language = monacoLanguageFor(tab.path, tab.language);
  const isDirty = tab.content !== tab.saved;

  return (
    <div className="flex h-full min-h-0 flex-col bg-input">
      <div className="min-h-0 flex-1">
        <Editor
          height="100%"
          path={tab.path}
          language={language}
          value={tab.content}
          theme={aiMonacoTheme()}
          beforeMount={() => configureAiMonaco()}
          onMount={handleMount}
          onChange={(value) => {
            if (!readOnly && !tab.readOnly) onChangeRef.current(tab.path, value ?? '');
          }}
          loading={
            <div className="flex h-full items-center justify-center gap-2 text-xs text-muted">
              <span className="h-4 w-4 animate-spin rounded-full border-2 border-primary/40 border-t-primary" />
              Chargement de l'éditeur…
            </div>
          }
          options={{
            readOnly: readOnly || Boolean(tab.readOnly),
            fontFamily: '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace',
            fontSize: 13,
            lineHeight: 20,
            fontLigatures: true,
            tabSize: 4,
            insertSpaces: true,
            detectIndentation: false,
            automaticLayout: true,
            minimap: { enabled: true, scale: 1, showSlider: 'mouseover' },
            scrollBeyondLastLine: false,
            smoothScrolling: true,
            cursorBlinking: 'smooth',
            cursorSmoothCaretAnimation: 'on',
            renderLineHighlight: 'all',
            lineNumbersMinChars: 3,
            glyphMargin: false,
            folding: true,
            showFoldingControls: 'mouseover',
            bracketPairColorization: { enabled: true },
            guides: { bracketPairs: true, indentation: true },
            padding: { top: 10, bottom: 16 },
            wordWrap: 'off',
            quickSuggestions: { other: true, comments: false, strings: false },
            suggestOnTriggerCharacters: true,
            acceptSuggestionOnEnter: 'on',
            tabCompletion: 'on',
            formatOnPaste: false,
            formatOnType: false,
            scrollbar: { verticalScrollbarSize: 9, horizontalScrollbarSize: 9, useShadows: false },
            fixedOverflowWidgets: true,
            contextmenu: true,
            find: { addExtraSpaceOnTop: false, seedSearchStringFromSelection: 'selection' },
          }}
        />
      </div>
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-t border-border/60 bg-bg px-3 py-1.5 text-[10.5px] text-muted">
        <div className="flex min-w-0 items-center gap-3">
          <span className="truncate font-mono text-text/80">{tab.path}</span>
          {isDirty && <span className="text-warning">● modifications non enregistrées</span>}
          {(readOnly || tab.readOnly) && (
            <span className="inline-flex items-center gap-1 text-warning">
              <Lock size={10} /> lecture seule
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-3">
          {tab.path.endsWith('.py') && (
            <span className={cn('inline-flex items-center gap-1', analyzing && 'animate-pulse')}>
              {errors.length > 0 ? (
                <span className="inline-flex items-center gap-1 text-danger">
                  <AlertCircle size={11} /> {errors.length}
                </span>
              ) : (
                <span className="text-success">✓</span>
              )}
              {warnings.length > 0 && (
                <span className="inline-flex items-center gap-1 text-warning">
                  <AlertTriangle size={11} /> {warnings.length}
                </span>
              )}
              {infos.length > 0 && (
                <span className="inline-flex items-center gap-1">
                  <Info size={11} /> {infos.length}
                </span>
              )}
              <span title="Analyse : Ruff si disponible sur le serveur, sinon contrôle de syntaxe Python.">
                {ruffAvailable === false ? 'syntaxe Python' : 'Ruff'}
              </span>
            </span>
          )}
          <span>Ln {position.line}, Col {position.column}</span>
          <span className="uppercase">{language}</span>
          <span>Espaces : 4</span>
          <span>UTF-8</span>
        </div>
      </div>
    </div>
  );
}
