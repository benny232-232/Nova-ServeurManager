import type { ReactNode } from 'react';
import { useNavigate } from 'react-router-dom';
import { AlertTriangle, BrainCircuit, Lock, Settings } from 'lucide-react';
import { Alert, Button, Card, EmptyState, PageHeader } from './ui';
import { usePreferences } from '../hooks/usePreferences';

/**
 * Garde du mode alpha.
 *
 * NOVA AI Studio n'est pas terminé : les pages IA restent fermées tant que
 * l'utilisateur n'a pas activé le mode Alpha dans Paramètres → Interface.
 * Quand le mode est actif, un bandeau rappelle que des bugs sont possibles.
 */
export function AlphaGate({ children }: { children: ReactNode }) {
  const { prefs } = usePreferences();
  const navigate = useNavigate();

  if (prefs.alpha !== 1) {
    return (
      <div className="space-y-4">
        <PageHeader
          title="NOVA AI Studio"
          icon={<BrainCircuit size={22} />}
          subtitle="Module d’IA en cours de fabrication."
          badge={<span className="text-xs font-semibold text-warning">IA en cours de fabrication</span>}
        />
        <Card>
          <EmptyState
            icon={<Lock size={20} />}
            title="IA en cours de fabrication"
            description="NOVA AI Studio n’est pas terminé : il reste fermé par défaut. Activez le mode Alpha dans Paramètres → Interface pour le voir en avant-première, avant tout le monde. Attention : cette version peut encore avoir des bugs."
            action={
              <Button variant="secondary" icon={<Settings size={14} />} onClick={() => navigate('/settings?tab=interface')}>
                Ouvrir les paramètres
              </Button>
            }
          />
        </Card>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <Alert
        tone="warning"
        title="Version alpha — IA en cours de fabrication"
        action={
          <Button size="sm" variant="ghost" onClick={() => navigate('/settings?tab=interface')}>
            Désactiver
          </Button>
        }
      >
        Vous voyez les nouveautés avant tout le monde. Ces fonctions peuvent encore avoir des bugs : ne les utilisez pas en production.
      </Alert>
      {children}
    </div>
  );
}
