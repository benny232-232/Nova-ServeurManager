import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  Bot,
  Check,
  CheckCircle2,
  Code2,
  Copy,
  HelpCircle,
  Lightbulb,
  Send,
  Sparkles,
} from 'lucide-react';
import { Alert, Badge, Button, Card, EmptyState, Spinner, Toggle, cn } from '../components/ui';
import { aiApi, type AiAssistantResponse } from '../services/ai';
import { errorMessage } from '../services/format';
import { MarkdownLite, Notice } from './shared';

interface AiAssistantPanelProps {
  projectId: string;
  filePath: string | null;
  code: string;
  onInsertCode?: (snippet: string) => void;
}

type AssistantMode = 'explain_error' | 'explain_formula' | 'analyze' | 'improve' | 'explain_function' | 'general';

const MODES: Array<{ id: AssistantMode; label: string; description: string; icon: typeof Bot }> = [
  { id: 'explain_error', label: 'Expliquer une erreur Python', description: 'Traceback, exception, message d\'erreur du terminal', icon: AlertTriangle },
  { id: 'explain_formula', label: 'Expliquer une formule', description: 'Formule mathématique ou concept (sigmoïde, gradient, perte…)', icon: HelpCircle },
  { id: 'analyze', label: 'Analyser le script courant', description: 'Structure, fonctions, imports, problèmes détectés', icon: Code2 },
  { id: 'improve', label: 'Proposer des améliorations', description: 'Pistes concrètes pour le script ouvert (sans le modifier)', icon: Lightbulb },
  { id: 'explain_function', label: 'Expliquer une fonction', description: 'Rôle, paramètres, retour, points d\'attention', icon: Sparkles },
  { id: 'general', label: 'Question sur les réseaux de neurones', description: 'Question générale : apprentissage, couches, données…', icon: Bot },
];

const EXAMPLE_QUESTIONS = [
  'Comment fonctionne la rétropropagation du gradient ?',
  'Qu\'est-ce que le taux d\'apprentissage ?',
  'Pourquoi normaliser les entrées ?',
  'Quelle différence entre entraînement, validation et test ?',
  'Comment éviter le surapprentissage (overfitting) ?',
];

function looksLikeCode(suggestion: string): boolean {
  if (suggestion.includes('\n')) return true;
  return /^(def |class |import |from |for |while |if |elif |else:|return |print\(|[A-Za-z_]\w*\s*=\s*)/.test(suggestion.trim());
}

function modeLabel(mode: string): string {
  return MODES.find((item) => item.id === mode)?.label ?? mode;
}

export function AiAssistantPanel({ projectId, filePath, code, onInsertCode }: AiAssistantPanelProps) {
  const [mode, setMode] = useState<AssistantMode>('explain_error');
  const [question, setQuestion] = useState('');
  const [errorText, setErrorText] = useState('');
  const [functionName, setFunctionName] = useState('');
  const [includeCode, setIncludeCode] = useState(true);
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<AiAssistantResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [copied, setCopied] = useState<number | null>(null);

  // Réinitialisation au changement de projet.
  useEffect(() => {
    setResult(null);
    setError(null);
    setLocalError(null);
    setNotice(null);
    setErrorText('');
    setQuestion('');
    setFunctionName('');
  }, [projectId]);

  const functions = useMemo(() => {
    const names: string[] = [];
    const regex = /^\s*(?:async\s+)?def\s+([A-Za-z_]\w*)/gm;
    let match: RegExpExecArray | null;
    while ((match = regex.exec(code)) !== null) names.push(match[1]);
    return names;
  }, [code]);

  useEffect(() => {
    if (mode === 'explain_function') {
      setFunctionName((prev) => (prev && functions.includes(prev) ? prev : functions[0] ?? ''));
    }
    setLocalError(null);
  }, [mode, functions]);

  const usesFile = mode === 'analyze' || mode === 'improve' || mode === 'explain_function';
  const currentMode = MODES.find((item) => item.id === mode) ?? MODES[0];

  const submit = async () => {
    setLocalError(null);
    setError(null);
    setNotice(null);
    setCopied(null);

    if (usesFile && !filePath) {
      setLocalError("Ouvrez d'abord un fichier Python dans l'éditeur : l'assistant analysera son contenu actuel (y compris les modifications non enregistrées).");
      return;
    }
    if (usesFile && !code.trim()) {
      setLocalError('Le fichier ouvert est vide : il n\'y a rien à analyser.');
      return;
    }
    if (mode === 'explain_error' && !errorText.trim()) {
      setLocalError('Collez le message d\'erreur ou le traceback à expliquer.');
      return;
    }
    if (mode === 'explain_formula' && !question.trim()) {
      setLocalError('Écrivez la formule ou la question à expliquer.');
      return;
    }
    if (mode === 'general' && !question.trim()) {
      setLocalError('Posez une question.');
      return;
    }
    if (mode === 'explain_function' && !functionName.trim()) {
      setLocalError(functions.length === 0 ? "Aucune fonction « def » n'a été trouvée dans le fichier ouvert. Choisissez plutôt « Analyser le script courant »." : 'Choisissez une fonction.');
      return;
    }

    setLoading(true);
    try {
      const payload = {
        mode,
        question: question.trim(),
        code: usesFile ? code : includeCode && filePath ? code : '',
        error: mode === 'explain_error' ? errorText.trim() : '',
        path: filePath ?? undefined,
        function_name: mode === 'explain_function' ? functionName.trim() : undefined,
      };
      const response = await aiApi.assistant(projectId, payload);
      setResult(response);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  };

  const copySuggestion = async (text: string, index: number) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(index);
      window.setTimeout(() => setCopied((value) => (value === index ? null : value)), 1800);
    } catch {
      setNotice('Copie impossible dans ce navigateur : sélectionnez le texte manuellement.');
    }
  };

  const insertSuggestion = (text: string) => {
    if (!onInsertCode) return;
    onInsertCode(text);
    setNotice("Suggestion insérée à la fin du fichier ouvert dans l'éditeur (non enregistrée). Relisez-la, adaptez-la, puis enregistrez avec Ctrl+S : rien n'est appliqué automatiquement.");
  };

  return (
    <div className="space-y-3">
      <Alert tone="info" title="Assistant de développement local — suggestions uniquement">
        L'assistant analyse le texte de votre code et vos messages avec des règles locales et déterministes (aucun service externe, aucune clé, aucun envoi de données).
        <strong className="font-semibold"> Il ne modifie jamais le code, n'exécute rien et n'enregistre rien à votre place.</strong> Les éléments proposés restent des suggestions : vous seul décidez de les copier, les insérer ou les enregistrer.
      </Alert>

      <Card title="Que voulez-vous faire ?" icon={<Bot size={15} />} subtitle="Choisissez un type d'aide puis remplissez les champs correspondants">
        <div className="space-y-3">
          <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
            {MODES.map((item) => {
              const Icon = item.icon;
              const active = item.id === mode;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setMode(item.id)}
                  aria-pressed={active}
                  className={cn(
                    'flex items-start gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors',
                    active ? 'border-primary/60 bg-primary/10' : 'border-border/70 bg-surface/40 hover:border-primary/35 hover:bg-card',
                  )}
                >
                  <span className={cn('mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-lg', active ? 'bg-primary/20 text-primary' : 'bg-input text-muted')}>
                    <Icon size={14} />
                  </span>
                  <span className="min-w-0">
                    <span className="block text-xs font-semibold text-text">{item.label}</span>
                    <span className="mt-0.5 block text-[10.5px] leading-snug text-muted">{item.description}</span>
                  </span>
                </button>
              );
            })}
          </div>

          <div className="rounded-xl border border-border/70 bg-surface/40 p-3 text-[11px] text-muted">
            <span className="font-semibold text-text">Contexte :</span>{' '}
            {filePath ? (
              <>
                fichier ouvert <span className="font-mono text-text">{filePath}</span> ({code.split('\n').length} lignes, {code.length} caractères)
                {usesFile ? ' — c\'est ce contenu (non enregistré inclus) qui sera analysé.' : includeCode ? ' — sera joint comme contexte optionnel.' : ''}
              </>
            ) : (
              <>aucun fichier ouvert dans l'éditeur. Les modes « Analyser », « Améliorer » et « Expliquer une fonction » nécessitent un fichier ouvert.</>
            )}
          </div>

          {mode === 'explain_error' && (
            <div className="space-y-3">
              <div>
                <label className="label" htmlFor="ai-assist-error">Message d'erreur / traceback</label>
                <textarea
                  id="ai-assist-error"
                  className="input min-h-[130px] font-mono text-xs leading-relaxed"
                  value={errorText}
                  spellCheck={false}
                  onChange={(event) => setErrorText(event.target.value)}
                  placeholder={'Traceback (most recent call last):\n  File "train.py", line 12, in <module>\n    ...\nValueError: ...'}
                />
                <p className="mt-1 text-[11px] text-muted">Copiez le message depuis le terminal IA (onglet Sortie) ou collez-le ici. Les numéros de ligne et le type d'exception aident l'analyse.</p>
              </div>
              <div>
                <label className="label" htmlFor="ai-assist-error-question">Question complémentaire (optionnel)</label>
                <input id="ai-assist-error-question" className="input input-sm" value={question} onChange={(event) => setQuestion(event.target.value)} placeholder="ex. pourquoi cette erreur apparaît-elle à cette ligne ?" maxLength={1000} />
              </div>
            </div>
          )}

          {(mode === 'explain_formula' || mode === 'general') && (
            <div className="space-y-3">
              <div>
                <label className="label" htmlFor="ai-assist-question">{mode === 'explain_formula' ? 'Formule, concept ou question' : 'Votre question'}</label>
                <textarea
                  id="ai-assist-question"
                  className="input min-h-[90px] text-xs leading-relaxed"
                  value={question}
                  onChange={(event) => setQuestion(event.target.value)}
                  placeholder={mode === 'explain_formula' ? 'ex. sigmoid(z) = 1 / (1 + exp(-z)) — à quoi sert-elle ?' : 'ex. comment fonctionne la rétropropagation du gradient ?'}
                  maxLength={4000}
                />
              </div>
              {(mode === 'general' || mode === 'explain_formula') && (
                <div className="flex flex-wrap gap-1.5">
                  {EXAMPLE_QUESTIONS.map((example) => (
                    <button
                      key={example}
                      type="button"
                      className="rounded-lg border border-border/70 bg-card/60 px-2 py-1 text-[11px] text-muted transition-colors hover:border-primary/40 hover:text-text"
                      onClick={() => setQuestion(example)}
                    >
                      {example}
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}

          {mode === 'explain_function' && (
            <div className="grid gap-3 sm:grid-cols-2">
              <div>
                <label className="label" htmlFor="ai-assist-function">Fonction à expliquer (fichier ouvert)</label>
                {functions.length > 0 ? (
                  <select id="ai-assist-function" className="input input-sm font-mono" value={functionName} onChange={(event) => setFunctionName(event.target.value)}>
                    {functions.map((name) => (
                      <option key={name} value={name}>{name}()</option>
                    ))}
                  </select>
                ) : (
                  <input id="ai-assist-function" className="input input-sm font-mono" value={functionName} onChange={(event) => setFunctionName(event.target.value)} placeholder="nom_fonction" />
                )}
                <p className="mt-1 text-[10.5px] text-muted">
                  {functions.length > 0 ? `${functions.length} fonction(s) trouvée(s) dans le fichier : ${functions.join(', ')}` : 'Aucune fonction « def » trouvée dans le fichier ouvert.'}
                </p>
              </div>
              <div>
                <label className="label" htmlFor="ai-assist-function-question">Question complémentaire (optionnel)</label>
                <input id="ai-assist-function-question" className="input input-sm" value={question} onChange={(event) => setQuestion(event.target.value)} placeholder="ex. que retourne-t-elle ?" maxLength={1000} />
              </div>
            </div>
          )}

          {(mode === 'analyze' || mode === 'improve') && (
            <div className="rounded-xl border border-border/70 bg-card/50 px-3 py-2.5 text-[11.5px] leading-relaxed text-muted">
              {mode === 'analyze'
                ? "L'assistant lit le fichier ouvert (sans l'exécuter) : nombre de lignes, fonctions, classes, imports, erreur de syntaxe éventuelle, puis applique des règles de qualité (fonctions sans docstring, print de debug, boucles non bornées, etc.)."
                : "L'assistant analyse le fichier ouvert et liste des pistes d'amélioration concrètes (lisibilité, sécurité, qualité des données, structure). Aucune modification n'est appliquée : à vous de choisir."}
              {filePath ? (
                <span className="mt-1 block">Fichier analysé : <span className="font-mono text-text">{filePath}</span></span>
              ) : (
                <span className="mt-1 block text-warning">Aucun fichier ouvert : ouvrez un fichier Python dans l'explorateur ou l'éditeur.</span>
              )}
            </div>
          )}

          {(mode === 'explain_error' || mode === 'explain_formula') && filePath && (
            <Toggle
              checked={includeCode}
              onChange={setIncludeCode}
              label="Joindre le fichier ouvert comme contexte"
              description={`Le contenu actuel de ${filePath} est envoyé à l'assistant local pour situer l'erreur ou la formule dans votre code.`}
            />
          )}

          {localError && <Alert tone="warning">{localError}</Alert>}
          {error && <Alert tone="danger" title="Assistant">{error}</Alert>}

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
            <p className="text-[11px] text-muted">
              Mode sélectionné : <span className="font-medium text-text">{currentMode.label}</span>
            </p>
            <Button variant="primary" icon={<Send size={14} />} loading={loading} onClick={() => void submit()}>
              Demander à l'assistant
            </Button>
          </div>
        </div>
      </Card>

      {loading && !result && (
        <Card><div className="flex items-center gap-2 py-3 text-xs text-muted"><Spinner size={14} /> Analyse locale en cours…</div></Card>
      )}

      {!result && !loading && (
        <Card>
          <EmptyState
            compact
            icon={<Sparkles size={18} />}
            title="Aucune réponse pour le moment"
            description="Choisissez un mode ci-dessus puis lancez la demande. L'assistant explique, analyse et propose des pistes — il n'applique jamais rien tout seul. Pour le code exécuté, utilisez le terminal IA : la sortie réelle des scripts y est affichée."
          />
        </Card>
      )}

      {result && (
        <Card
          title={
            <span className="flex flex-wrap items-center gap-2">
              Réponse de l'assistant
              <Badge tone="muted" dot>Aucune modification appliquée</Badge>
            </span>
          }
          icon={<Bot size={15} />}
          subtitle={`${modeLabel(result.mode)}${filePath ? ` · contexte ${filePath}` : ''} · réponse générée localement, sans exécution de code`}
          actions={<Badge tone={result.applied ? 'warning' : 'success'}>{result.applied ? 'Modification appliquée' : 'Suggestion seulement'}</Badge>}
        >
          <div className="space-y-3">
            <div className="rounded-xl border border-border/70 bg-surface/40 px-3 py-3">
              <MarkdownLite text={result.answer || '(réponse vide)'} />
            </div>

            {result.error && (
              <div className="rounded-xl border border-warning/30 bg-warning/10 px-3 py-2.5 text-xs">
                <p className="mb-1 flex items-center gap-1.5 font-semibold text-text"><AlertTriangle size={13} className="text-warning" /> Erreur analysée</p>
                <p className="font-mono text-[11px] text-text">
                  {result.error.type}
                  {result.error.line !== null && result.error.line !== undefined ? ` · ligne ${result.error.line}` : ''}
                  {result.error.file ? ` · ${result.error.file}` : ''}
                </p>
                <p className="mt-0.5 text-[11.5px] text-muted">{result.error.message}</p>
                {result.error.code_line && <pre className="mt-1.5 overflow-auto rounded-lg bg-input px-2 py-1 font-mono text-[11px] text-text">{result.error.code_line}</pre>}
              </div>
            )}

            {result.analysis && (
              <div className="space-y-2.5 rounded-xl border border-border/70 bg-surface/40 p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="text-xs font-semibold text-text">Analyse statique de <span className="font-mono">{result.analysis.filename}</span></p>
                  <Badge tone={result.analysis.syntax_ok ? 'success' : 'danger'} dot>
                    {result.analysis.syntax_ok ? 'Syntaxe valide' : `Erreur de syntaxe ligne ${result.analysis.syntax_error?.line ?? '?'}`}
                  </Badge>
                </div>
                {!result.analysis.syntax_ok && result.analysis.syntax_error && (
                  <div className="rounded-lg border border-danger/30 bg-danger/10 px-2.5 py-2 font-mono text-[11px] text-text">
                    ligne {result.analysis.syntax_error.line}, colonne {result.analysis.syntax_error.column} : {result.analysis.syntax_error.message}
                  </div>
                )}
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-5">
                  {[
                    { label: 'Lignes', value: result.analysis.lines },
                    { label: 'Lignes non vides', value: result.analysis.non_empty_lines },
                    { label: 'Fonctions', value: result.analysis.functions.length },
                    { label: 'Classes', value: result.analysis.classes.length },
                    { label: 'Imports', value: result.analysis.imports.length },
                  ].map((tile) => (
                    <div key={tile.label} className="rounded-lg border border-border/60 bg-card/60 px-2 py-1.5">
                      <p className="text-[9.5px] font-semibold uppercase tracking-wider text-muted">{tile.label}</p>
                      <p className="font-mono text-sm font-semibold text-text">{tile.value}</p>
                    </div>
                  ))}
                </div>

                {result.analysis.functions.length > 0 && (
                  <div>
                    <p className="mb-1 text-[11px] font-semibold text-text">Fonctions détectées</p>
                    <div className="max-h-[150px] space-y-1 overflow-auto">
                      {result.analysis.functions.map((fn) => (
                        <div key={`${fn.name}-${fn.line}`} className="flex flex-wrap items-center gap-x-2 gap-y-0.5 rounded-lg border border-border/60 bg-card/60 px-2.5 py-1.5 font-mono text-[11px]">
                          <span className="font-semibold text-primary">{fn.is_async ? 'async ' : ''}{fn.name}({fn.args.join(', ')})</span>
                          <span className="text-muted">ligne {fn.line} · {fn.length} ligne(s)</span>
                          {!fn.has_docstring && <Badge tone="warning">sans docstring</Badge>}
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {result.analysis.classes.length > 0 && (
                  <div>
                    <p className="mb-1 text-[11px] font-semibold text-text">Classes détectées</p>
                    <div className="flex flex-wrap gap-1.5">
                      {result.analysis.classes.map((cls) => (
                        <span key={`${cls.name}-${cls.line}`} className="rounded-lg border border-border/60 bg-card/60 px-2 py-1 font-mono text-[11px] text-text">
                          class {cls.name} <span className="text-muted">ligne {cls.line} · {cls.length} ligne(s)</span>
                          {!cls.has_docstring && <span className="ml-1 text-warning">sans docstring</span>}
                        </span>
                      ))}
                    </div>
                  </div>
                )}

                {result.analysis.imports.length > 0 && (
                  <div>
                    <p className="mb-1 text-[11px] font-semibold text-text">Imports</p>
                    <div className="flex flex-wrap gap-1.5">
                      {result.analysis.imports.map((imp, index) => (
                        <span key={`${imp.module}-${imp.line}-${index}`} className="rounded-md bg-input px-1.5 py-0.5 font-mono text-[10.5px] text-muted">
                          {imp.module}{imp.alias ? ` as ${imp.alias}` : ''} <span className="opacity-70">L{imp.line}</span>
                        </span>
                      ))}
                    </div>
                  </div>
                )}

                {result.analysis.issues.length > 0 && (
                  <div>
                    <p className="mb-1 text-[11px] font-semibold text-text">Points relevés ({result.analysis.issues.length})</p>
                    <div className="max-h-[220px] space-y-1.5 overflow-auto">
                      {result.analysis.issues.map((issue, index) => (
                        <div key={index} className="rounded-lg border border-border/60 bg-card/60 px-2.5 py-2 text-[11px]">
                          <p className="flex flex-wrap items-center gap-1.5">
                            <Badge tone={issue.severity === 'error' ? 'danger' : issue.severity === 'warning' ? 'warning' : 'info'}>{issue.severity === 'error' ? 'erreur' : issue.severity === 'warning' ? 'avertissement' : 'info'}</Badge>
                            {issue.line !== undefined && issue.line !== null && <span className="font-mono text-muted">ligne {issue.line}</span>}
                            <span className="text-text">{issue.message}</span>
                          </p>
                          <p className="mt-1 text-muted"><span className="font-medium text-text">Piste :</span> {issue.suggestion}</p>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
                {result.analysis.syntax_ok && result.analysis.issues.length === 0 && (
                  <p className="flex items-center gap-1.5 text-[11.5px] text-text"><CheckCircle2 size={13} className="text-success" /> Aucun problème détecté par les règles locales d'analyse.</p>
                )}
              </div>
            )}

            {result.suggestions.length > 0 && (
              <div>
                <p className="mb-1.5 flex items-center gap-1.5 text-xs font-semibold text-text"><Lightbulb size={13} className="text-warning" /> Suggestions (non appliquées)</p>
                <ol className="space-y-1.5">
                  {result.suggestions.map((suggestion, index) => (
                    <li key={index} className="flex items-start gap-2 rounded-xl border border-border/70 bg-card/50 px-2.5 py-2">
                      <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-primary/15 font-mono text-[10px] font-semibold text-primary">{index + 1}</span>
                      <p className={cn('min-w-0 flex-1 text-[11.5px] leading-relaxed text-text', looksLikeCode(suggestion) && 'whitespace-pre-wrap font-mono text-[11px]')}>{suggestion}</p>
                      <div className="flex shrink-0 items-center gap-1">
                        <button type="button" className="btn-icon h-7 w-7" title="Copier cette suggestion" aria-label="Copier la suggestion" onClick={() => void copySuggestion(suggestion, index)}>
                          {copied === index ? <Check size={13} className="text-success" /> : <Copy size={13} />}
                        </button>
                        {onInsertCode && filePath && looksLikeCode(suggestion) && (
                          <Button size="sm" variant="ghost" className="px-2 py-1 text-[10.5px]" onClick={() => insertSuggestion(suggestion)} title="Insérer à la fin du fichier ouvert dans l'éditeur (non enregistré)">
                            Insérer dans l'éditeur
                          </Button>
                        )}
                      </div>
                    </li>
                  ))}
                </ol>
              </div>
            )}

            {notice && <Notice tone="muted">{notice}</Notice>}
            <div className="flex items-start gap-2 rounded-xl border border-border/70 bg-surface/40 px-3 py-2 text-[10.5px] leading-relaxed text-muted">
              <Badge tone="muted" className="shrink-0">Rappel</Badge>
              <span>{result.disclaimer || "L'assistant ne modifie jamais le code automatiquement. Les suggestions sont distinctes du code réellement exécuté : seule la sortie du terminal IA correspond à ce que Python a exécuté."}</span>
            </div>
          </div>
        </Card>
      )}
    </div>
  );
}
