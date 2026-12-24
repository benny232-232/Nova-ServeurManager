/**
 * Configuration Monaco Editor pour NOVA AI Studio : workers Vite, thème NOVA,
 * complétion Python (mots-clés, fonctions natives, extraits, symboles du projet).
 */
import * as monaco from 'monaco-editor/esm/vs/editor/editor.api';
import 'monaco-editor/esm/vs/basic-languages/python/python.contribution';
import 'monaco-editor/esm/vs/basic-languages/markdown/markdown.contribution';
import 'monaco-editor/esm/vs/basic-languages/shell/shell.contribution';
import 'monaco-editor/esm/vs/basic-languages/yaml/yaml.contribution';
import 'monaco-editor/esm/vs/basic-languages/ini/ini.contribution';
import 'monaco-editor/esm/vs/basic-languages/css/css.contribution';
import 'monaco-editor/esm/vs/basic-languages/html/html.contribution';
import 'monaco-editor/esm/vs/basic-languages/javascript/javascript.contribution';
import 'monaco-editor/esm/vs/basic-languages/typescript/typescript.contribution';
import EditorWorker from 'monaco-editor/esm/vs/editor/editor.worker?worker';
import { loader } from '@monaco-editor/react';

// Worker unique (pas de serveur de langage externe : analyse Python via Ruff côté serveur).
(self as unknown as { MonacoEnvironment?: { getWorker: (moduleId: string, label: string) => Worker } }).MonacoEnvironment = {
  getWorker: () => new EditorWorker(),
};

loader.config({ monaco: monaco as unknown as typeof import('monaco-editor') });

export { monaco };

let configured = false;
let projectSymbols: Array<{ name: string; detail: string; kind: 'function' | 'class' }> = [];

/** Canaux RGB d'une variable de thème NOVA ("--c-input"), avec repli si absente. */
function tokenChannels(variable: string, fallback: string): [number, number, number] {
  const parse = (raw: string): [number, number, number] | null => {
    const parts = raw
      .trim()
      .replace(/\s+/g, ' ')
      .split(/[\s,]+/)
      .map((part) => Number(part));
    return parts.length >= 3 && parts.slice(0, 3).every((value) => Number.isFinite(value))
      ? [parts[0], parts[1], parts[2]]
      : null;
  };
  let raw = '';
  if (typeof window !== 'undefined') {
    try {
      raw = getComputedStyle(document.documentElement).getPropertyValue(variable).trim();
    } catch {
      raw = '';
    }
  }
  return parse(raw) ?? parse(fallback) ?? [148, 163, 196];
}

/** Couleur Monaco (#rrggbb ou #rrggbbaa) lue dans les jetons du thème actif. */
function tokenColor(variable: string, fallback: string, alpha?: number): string {
  const [r, g, b] = tokenChannels(variable, fallback);
  const toHex = (value: number) => value.toString(16).padStart(2, '0');
  const base = `#${toHex(r)}${toHex(g)}${toHex(b)}`;
  if (alpha === undefined) return base;
  return `${base}${toHex(Math.round(Math.max(0, Math.min(1, alpha)) * 255))}`;
}

/** Mélange deux jetons (t = 0 → a, t = 1 → b). */
function tokenMix(a: string, b: string, t: number, alpha?: number): string {
  const first = tokenChannels(a, '13 18 32');
  const second = tokenChannels(b, '241 245 255');
  const amount = Math.max(0, Math.min(1, t));
  const toHex = (value: number) => Math.round(value).toString(16).padStart(2, '0');
  const base = `#${toHex(first[0] + (second[0] - first[0]) * amount)}${toHex(first[1] + (second[1] - first[1]) * amount)}${toHex(first[2] + (second[2] - first[2]) * amount)}`;
  if (alpha === undefined) return base;
  return `${base}${toHex(Math.max(0, Math.min(1, alpha)) * 255)}`;
}

/** Construit le thème Monaco à partir des jetons CSS actifs (aucune couleur en dur). */
function defineNovaTheme(): void {
  monaco.editor.defineTheme('nova-ai-dark', {
    base: 'vs-dark',
    inherit: true,
    rules: [
      { token: 'comment', foreground: tokenColor('--c-muted', '143 163 196'), fontStyle: 'italic' },
      { token: 'keyword', foreground: tokenColor('--c-primary', '59 130 255') },
      { token: 'string', foreground: tokenColor('--c-success', '46 229 157') },
      { token: 'number', foreground: tokenColor('--c-warning', '255 201 60') },
      { token: 'type', foreground: tokenMix('--c-primary', '--c-text', 0.55) },
      { token: 'identifier', foreground: tokenColor('--c-text', '241 245 255') },
      { token: 'delimiter', foreground: tokenColor('--c-muted', '143 163 196') },
      { token: 'operator', foreground: tokenMix('--c-secondary', '--c-text', 0.3) },
      { token: 'tag', foreground: tokenColor('--c-secondary', '88 166 255') },
      { token: 'attribute.name', foreground: tokenColor('--c-warning', '255 201 60') },
      { token: 'string.key.json', foreground: tokenColor('--c-primary', '59 130 255') },
      { token: 'string.value.json', foreground: tokenColor('--c-success', '46 229 157') },
      { token: 'keyword.json', foreground: tokenColor('--c-warning', '255 201 60') },
    ],
    colors: {
      'editor.background': tokenColor('--c-input', '11 16 28'),
      'editor.foreground': tokenColor('--c-text', '241 245 255'),
      'editor.lineHighlightBackground': tokenColor('--c-card', '18 26 43'),
      'editor.selectionBackground': tokenColor('--c-primary', '59 130 255', 0.33),
      'editor.inactiveSelectionBackground': tokenColor('--c-primary', '59 130 255', 0.16),
      'editorLineNumber.foreground': tokenColor('--c-muted', '143 163 196', 0.7),
      'editorLineNumber.activeForeground': tokenColor('--c-text', '241 245 255'),
      'editorCursor.foreground': tokenColor('--c-primary', '59 130 255'),
      'editor.selectionHighlightBackground': tokenColor('--c-primary', '59 130 255', 0.2),
      'editorIndentGuide.background1': tokenColor('--c-border', '34 48 74'),
      'editorIndentGuide.activeBackground1': tokenColor('--c-muted', '143 163 196'),
      'editorGutter.background': tokenColor('--c-bg', '7 9 15'),
      'editorWidget.background': tokenColor('--c-card', '18 26 43'),
      'editorWidget.border': tokenColor('--c-border', '34 48 74'),
      'editorSuggestWidget.background': tokenColor('--c-card', '18 26 43'),
      'editorSuggestWidget.border': tokenColor('--c-border', '34 48 74'),
      'editorSuggestWidget.selectedBackground': tokenColor('--c-primary', '59 130 255', 0.22),
      'editorHoverWidget.background': tokenColor('--c-card', '18 26 43'),
      'editorHoverWidget.border': tokenColor('--c-border', '34 48 74'),
      'editorError.foreground': tokenColor('--c-danger', '255 61 87'),
      'editorWarning.foreground': tokenColor('--c-warning', '255 201 60'),
      'editorOverviewRuler.border': tokenColor('--c-border', '34 48 74', 0),
      'scrollbarSlider.background': tokenColor('--c-border', '34 48 74', 0.45),
      'scrollbarSlider.hoverBackground': tokenColor('--c-muted', '143 163 196', 0.55),
      'minimap.background': tokenColor('--c-bg', '7 9 15'),
    },
  });
}

/** Met à jour les symboles (fonctions/classes) proposés par l'autocomplétion. */
export function setAiProjectSymbols(symbols: Array<{ name: string; detail: string; kind: 'function' | 'class' }>): void {
  projectSymbols = symbols.slice(0, 200);
}

const PY_KEYWORDS = [
  'and', 'as', 'assert', 'async', 'await', 'break', 'class', 'continue', 'def', 'del', 'elif', 'else', 'except',
  'finally', 'for', 'from', 'global', 'if', 'import', 'in', 'is', 'lambda', 'nonlocal', 'not', 'or', 'pass',
  'raise', 'return', 'try', 'while', 'with', 'yield', 'match', 'case',
];
const PY_BUILTINS = [
  'print', 'len', 'range', 'enumerate', 'zip', 'int', 'float', 'str', 'bool', 'list', 'dict', 'set', 'tuple',
  'sum', 'min', 'max', 'abs', 'round', 'sorted', 'reversed', 'map', 'filter', 'any', 'all', 'isinstance', 'type',
  'open', 'input', 'super', 'object', 'Exception', 'ValueError', 'TypeError', 'KeyError', 'IndexError', 'RuntimeError',
  '__name__', '__init__', '__main__', 'True', 'False', 'None',
];
const SNIPPETS: Array<{ label: string; insertText: string; detail: string; documentation?: string }> = [
  { label: 'def', insertText: 'def ${1:nom}(${2:args}):\n    """${3:Description}"""\n    ${4:pass}\n', detail: 'Définir une fonction', documentation: 'Crée une fonction Python documentée.' },
  { label: 'class', insertText: 'class ${1:Nom}:\n    """${2:Description}"""\n\n    def __init__(self, ${3:args}):\n        ${4:pass}\n', detail: 'Définir une classe' },
  { label: 'for', insertText: 'for ${1:element} in ${2:sequence}:\n    ${3:pass}\n', detail: 'Boucle for' },
  { label: 'ifmain', insertText: 'if __name__ == "__main__":\n    ${1:main()}\n', detail: 'Point d\'entrée du script' },
  { label: 'import numpy', insertText: 'import numpy as np\n', detail: 'Importer NumPy' },
  { label: 'np.array', insertText: 'np.array(${1:donnees}, dtype=np.float64)', detail: 'Tableau NumPy' },
  { label: 'np.random.default_rng', insertText: 'np.random.default_rng(${1:42})', detail: 'Générateur aléatoire reproductible' },
  { label: 'sigmoid', insertText: 'def sigmoid(z):\n    """σ(z) = 1 / (1 + e^(-z))."""\n    return 1.0 / (1.0 + np.exp(-np.clip(z, -60, 60)))\n', detail: 'Fonction sigmoïde' },
  { label: 'neuron', insertText: 'def neurone(entrees, poids, biais):\n    """Somme pondérée + activation."""\n    z = sum(w * x for w, x in zip(poids, entrees)) + biais\n    return 1.0 / (1.0 + __import__("math").exp(-z))\n', detail: 'Neurone artificiel minimal' },
  { label: 'mse', insertText: 'def mse(predictions, cibles):\n    """Erreur quadratique moyenne."""\n    return sum((p - c) ** 2 for p, c in zip(predictions, cibles)) / len(cibles)\n', detail: 'Perte MSE' },
  { label: 'train_test_split', insertText: 'rng = np.random.default_rng(42)\nindices = rng.permutation(len(X))\n', detail: 'Mélanger les indices' },
  { label: 'argparse', insertText: 'import argparse\n\nparser = argparse.ArgumentParser(description="${1:Description}")\nparser.add_argument("--epochs", type=int, default=100)\nargs = parser.parse_args()\n', detail: 'Arguments en ligne de commande' },
  { label: 'assert', insertText: 'assert ${1:condition}, "${2:message}"', detail: 'Vérification (test simple)' },
  { label: 'try', insertText: 'try:\n    ${1:pass}\nexcept ${2:ValueError} as exc:\n    print(f"Erreur : {exc}")\n', detail: 'Bloc try/except' },
];

function kindForWord(word: string): monaco.languages.CompletionItemKind {
  if (PY_KEYWORDS.includes(word)) return monaco.languages.CompletionItemKind.Keyword;
  if (word === 'def' || word === 'class') return monaco.languages.CompletionItemKind.Snippet;
  return monaco.languages.CompletionItemKind.Function;
}

/** À appeler une seule fois avant d'afficher l'éditeur. */
export function configureAiMonaco(): void {
  // Le thème est (re)défini à chaque appel : il suit les jetons du thème NOVA actif.
  defineNovaTheme();
  if (configured) return;
  configured = true;

  // Complétion Python : mots-clés, fonctions natives, extraits et symboles du projet.
  monaco.languages.registerCompletionItemProvider('python', {
    triggerCharacters: ['.', '_'],
    provideCompletionItems(model, position) {
      const word = model.getWordUntilPosition(position);
      const range = {
        startLineNumber: position.lineNumber,
        endLineNumber: position.lineNumber,
        startColumn: word.startColumn,
        endColumn: word.endColumn,
      };
      const suggestions: monaco.languages.CompletionItem[] = [];
      const seen = new Set<string>();
      const add = (item: monaco.languages.CompletionItem) => {
        const key = `${String(item.label)}|${item.kind}`;
        if (seen.has(key)) return;
        seen.add(key);
        suggestions.push(item);
      };
      for (const kw of PY_KEYWORDS) {
        add({ label: kw, kind: monaco.languages.CompletionItemKind.Keyword, insertText: kw, range, detail: 'mot-clé Python' });
      }
      for (const fn of PY_BUILTINS) {
        add({ label: fn, kind: kindForWord(fn), insertText: fn, range, detail: 'Python intégré' });
      }
      for (const snippet of SNIPPETS) {
        add({
          label: snippet.label,
          kind: monaco.languages.CompletionItemKind.Snippet,
          insertText: snippet.insertText,
          insertTextRules: monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet,
          range,
          detail: snippet.detail,
          documentation: snippet.documentation,
        });
      }
      const npMembers = ['array', 'zeros', 'ones', 'arange', 'linspace', 'dot', 'mean', 'std', 'max', 'min', 'sum', 'exp', 'log', 'tanh', 'sqrt', 'argmax', 'reshape', 'savez_compressed', 'load', 'float64', 'int64', 'random'];
      for (const member of npMembers) {
        add({ label: `np.${member}`, kind: monaco.languages.CompletionItemKind.Function, insertText: `np.${member}`, range, detail: 'NumPy' });
        add({ label: member, kind: monaco.languages.CompletionItemKind.Method, insertText: member, range, detail: 'NumPy (np.' + member + ')' });
      }
      for (const symbol of projectSymbols) {
        add({
          label: symbol.name,
          kind: symbol.kind === 'class' ? monaco.languages.CompletionItemKind.Class : monaco.languages.CompletionItemKind.Function,
          insertText: symbol.name,
          range,
          detail: symbol.detail,
        });
      }
      return { suggestions };
    },
  });

  // Complétion JSON simple (clés fréquentes des configurations de datasets / modèles).
  monaco.languages.registerCompletionItemProvider('json', {
    triggerCharacters: ['"'],
    provideCompletionItems(model, position) {
      const word = model.getWordUntilPosition(position);
      const range = {
        startLineNumber: position.lineNumber,
        endLineNumber: position.lineNumber,
        startColumn: word.startColumn,
        endColumn: word.endColumn,
      };
      const keys = ['name', 'description', 'columns', 'rows', 'split', 'train', 'val', 'test', 'seed', 'type', 'number', 'string'];
      return {
        suggestions: keys.map((key) => ({
          label: `"${key}"`,
          kind: monaco.languages.CompletionItemKind.Property,
          insertText: `"${key}"`,
          range,
        })),
      };
    },
  });
}

export function aiMonacoTheme(): string {
  return 'nova-ai-dark';
}

/** Langage Monaco à partir du nom de fichier. */
export function monacoLanguageFor(path: string, fallback?: string): string {
  const lower = path.toLowerCase();
  if (lower.endsWith('.py')) return 'python';
  if (lower.endsWith('.md')) return 'markdown';
  if (lower.endsWith('.json')) return 'json';
  if (lower.endsWith('.sh')) return 'shell';
  if (lower.endsWith('.yaml') || lower.endsWith('.yml')) return 'yaml';
  if (lower.endsWith('.toml') || lower.endsWith('.ini') || lower.endsWith('.cfg') || lower.endsWith('.conf')) return 'ini';
  if (lower.endsWith('.html')) return 'html';
  if (lower.endsWith('.css')) return 'css';
  if (lower.endsWith('.js')) return 'javascript';
  if (lower.endsWith('.ts')) return 'typescript';
  if (lower.endsWith('.csv') || lower.endsWith('.tsv')) return 'plaintext';
  return fallback || 'plaintext';
}

/** Extrait les noms de fonctions et classes des fichiers Python du projet (pour l'autocomplétion). */
export function extractPythonSymbols(files: Array<{ path: string; content: string }>): Array<{ name: string; detail: string; kind: 'function' | 'class' }> {
  const symbols: Array<{ name: string; detail: string; kind: 'function' | 'class' }> = [];
  const seen = new Set<string>();
  for (const file of files) {
    if (!file.path.endsWith('.py')) continue;
    const lines = file.content.split('\n').slice(0, 600);
    for (const line of lines) {
      const fn = line.match(/^\s*(?:async\s+)?def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(([^)]{0,80})\)/);
      if (fn && !seen.has(`f:${fn[1]}`)) {
        seen.add(`f:${fn[1]}`);
        symbols.push({ name: fn[1], detail: `fonction · ${file.path}(${fn[2]})`, kind: 'function' });
        continue;
      }
      const cls = line.match(/^\s*class\s+([A-Za-z_][A-Za-z0-9_]*)/);
      if (cls && !seen.has(`c:${cls[1]}`)) {
        seen.add(`c:${cls[1]}`);
        symbols.push({ name: cls[1], detail: `classe · ${file.path}`, kind: 'class' });
      }
    }
  }
  return symbols;
}
