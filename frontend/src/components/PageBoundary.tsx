import { Component, type ErrorInfo, type ReactNode } from 'react';
import { AlertTriangle, RefreshCw } from 'lucide-react';
import { Button } from './ui';

/**
 * Garde de page : si une page lève une erreur à l'affichage, NOVA montre une
 * carte d'erreur à la place de la page et garde le menu, l'en-tête et les
 * notifications utilisables. Sans cette garde, une erreur affiche un écran blanc.
 */
export class PageBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[NOVA] Page en échec :', error, info.componentStack);
  }

  reset = () => this.setState({ error: null });

  render() {
    if (this.state.error) {
      return (
        <div className="card mx-auto max-w-2xl p-6">
          <div className="flex items-start gap-3">
            <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-danger/15 text-danger">
              <AlertTriangle size={20} />
            </span>
            <div className="min-w-0 flex-1">
              <h2 className="text-base font-bold text-text">Cette page a rencontré une erreur</h2>
              <p className="mt-1 text-sm leading-relaxed text-muted">
                Le reste de NOVA reste utilisable : choisissez une autre page dans le menu, ou réessayez.
              </p>
              <pre className="code-block mt-3 max-h-40 overflow-auto whitespace-pre-wrap text-[11.5px]">
                {this.state.error.message || String(this.state.error)}
              </pre>
              <div className="mt-4 flex flex-wrap gap-2">
                <Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={this.reset}>
                  Réessayer
                </Button>
                <Button size="sm" variant="ghost" onClick={() => window.location.reload()}>
                  Recharger NOVA
                </Button>
              </div>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

export default PageBoundary;
