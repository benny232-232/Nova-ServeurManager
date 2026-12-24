import { Link } from 'react-router-dom';
import { Compass } from 'lucide-react';

export default function NotFoundPage() {
  return (
    <div className="flex min-h-[60vh] flex-col items-center justify-center text-center">
      <span className="flex h-16 w-16 items-center justify-center rounded-2xl border border-border bg-card text-primary">
        <Compass size={28} />
      </span>
      <p className="mt-5 text-5xl font-extrabold tracking-tight text-text">404</p>
      <h1 className="mt-2 text-lg font-semibold text-text">Page introuvable</h1>
      <p className="mt-1 max-w-sm text-sm text-muted">La page demandée n'existe pas ou a été déplacée.</p>
      <Link to="/" className="btn-primary mt-6">
        Retour au tableau de bord
      </Link>
    </div>
  );
}
