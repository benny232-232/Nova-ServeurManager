import { useState, type ComponentType } from 'react';
import {
  AlertTriangle,
  CalendarX,
  CheckCircle2,
  Clock,
  Info,
  LockKeyhole,
  Power,
  PowerOff,
  RotateCw,
  Server,
  ShieldAlert,
  X,
} from 'lucide-react';
import { Alert, Button, Card, Input, Modal, PageHeader } from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api } from '../services/api';
import { errorMessage } from '../services/format';

type PowerAction = 'poweroff' | 'reboot' | 'cancel';

interface ActionConfig {
  title: string;
  buttonLabel: string;
  confirmText: string;
  description: string;
  details: string[];
  icon: ComponentType<{ size?: number | string; className?: string }>;
  iconBox: string;
  buttonVariant: 'danger' | 'warning' | 'primary';
}

const ACTIONS: Record<PowerAction, ActionConfig> = {
  poweroff: {
    title: 'Éteindre Fedora',
    buttonLabel: 'Éteindre le serveur',
    confirmText: 'ETEINDRE',
    description:
      'Coupe complètement le serveur Fedora. Tous les services (Minecraft, bot Discord, Playit, NOVA) s’arrêtent et toutes les connexions sont interrompues.',
    details: [
      'Toutes les sessions NOVA et le terminal sont coupées immédiatement.',
      'Le serveur devra être rallumé physiquement ou via une prise/console distante.',
      'Un délai permet d’annuler l’opération depuis cette page avant son exécution.',
    ],
    icon: PowerOff,
    iconBox: 'border-danger/25 bg-danger/10 text-danger',
    buttonVariant: 'danger',
  },
  reboot: {
    title: 'Redémarrer Fedora',
    buttonLabel: 'Redémarrer le serveur',
    confirmText: 'REDEMARRER',
    description:
      'Redémarre le serveur Fedora. Les services configurés sont relancés automatiquement après le redémarrage.',
    details: [
      'Toutes les connexions sont coupées pendant quelques minutes.',
      'Minecraft, Discord, Playit et NOVA redémarrent si leurs services sont activés au démarrage.',
      'Préférez un délai pour prévenir les joueurs ou annuler en cas d’erreur.',
    ],
    icon: RotateCw,
    iconBox: 'border-warning/25 bg-warning/10 text-warning',
    buttonVariant: 'warning',
  },
  cancel: {
    title: 'Annuler une opération planifiée',
    buttonLabel: 'Annuler l’opération planifiée',
    confirmText: 'ANNULER',
    description:
      'Annule une extinction ou un redémarrage planifié avec délai (commande shutdown -c). Sans opération en attente, aucune action n’est effectuée.',
    details: [
      'Fonctionne uniquement si l’opération a été planifiée avec un délai supérieur à 0 minute.',
      'Une extinction immédiate ne peut pas être annulée.',
      'Confirmation forte exigée (texte + mot de passe) pour éviter toute erreur.',
    ],
    icon: CalendarX,
    iconBox: 'border-primary/25 bg-primary/10 text-primary',
    buttonVariant: 'primary',
  },
};

const DELAY_OPTIONS = [0, 1, 5, 10, 15, 30, 60];

export default function PowerPage() {
  const { hasPerm } = useAuth();
  const canManage = hasPerm('power.manage');
  const t = useT();

  const [activeAction, setActiveAction] = useState<PowerAction | null>(null);
  const [delayMinutes, setDelayMinutes] = useState<number>(5);
  const [confirmText, setConfirmText] = useState('');
  const [password, setPassword] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [dialogError, setDialogError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const config = activeAction ? ACTIONS[activeAction] : null;
  const ConfigIcon = config?.icon;
  const expectedText = config?.confirmText ?? '';
  const confirmMatches = confirmText.trim().toUpperCase() === expectedText;

  const openDialog = (action: PowerAction) => {
    if (!canManage) return;
    setActiveAction(action);
    setDelayMinutes(action === 'cancel' ? 0 : 5);
    setConfirmText('');
    setPassword('');
    setDialogError(null);
    setNotice(null);
  };

  const closeDialog = () => {
    if (submitting) return;
    setActiveAction(null);
    setPassword('');
    setConfirmText('');
    setDialogError(null);
  };

  const submit = async () => {
    if (!activeAction || !config || submitting) return;
    if (!confirmMatches) {
      setDialogError(`Saisissez exactement « ${expectedText} » pour confirmer.`);
      return;
    }
    if (!password) {
      setDialogError('Le mot de passe de votre compte est requis.');
      return;
    }
    setSubmitting(true);
    setDialogError(null);
    try {
      const result = await api<{ ok: boolean; message?: string }>('/power/action', {
        method: 'POST',
        json: {
          action: activeAction,
          delay_minutes: activeAction === 'cancel' ? 0 : delayMinutes,
          confirm_text: confirmText.trim(),
          password,
        },
      });
      setActiveAction(null);
      setPassword('');
      setConfirmText('');
      setNotice(result.message || 'Opération d’alimentation exécutée.');
    } catch (err) {
      setDialogError(errorMessage(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="space-y-5">
      <PageHeader
        title={t('nav.power')}
        subtitle="Extinction, redémarrage et annulation planifiée du serveur Fedora."
        icon={<Power size={21} />}
      />

      {notice && (
        <Alert
          tone="success"
          title="Opération acceptée"
          action={
            <button type="button" className="btn-icon h-7 w-7" onClick={() => setNotice(null)} aria-label="Fermer">
              <X size={14} />
            </button>
          }
        >
          {notice}
        </Alert>
      )}

      <Alert tone="warning" title="Zone sensible">
        Ces opérations coupent toutes les connexions au serveur. Chaque action exige une confirmation forte : saisie
        exacte d’un texte de confirmation et vérification de votre mot de passe côté serveur.
      </Alert>

      {!canManage && (
        <Alert tone="info" title="Accès restreint">
          Votre rôle ne permet pas de piloter l’alimentation du serveur (permission <span className="font-mono">power.manage</span>{' '}
          requise pour les opérateurs et administrateurs).
        </Alert>
      )}

      <div className="grid gap-4 lg:grid-cols-3">
        {(Object.keys(ACTIONS) as PowerAction[]).map((action) => {
          const item = ACTIONS[action];
          const Icon = item.icon;
          return (
            <div key={action} className="card card-hover flex flex-col p-5">
              <div className="flex items-start justify-between gap-3">
                <span className={`flex h-11 w-11 items-center justify-center rounded-2xl border ${item.iconBox}`}>
                  <Icon size={21} />
                </span>
                {action === 'poweroff' ? (
                  <span className="badge-danger">Critique</span>
                ) : action === 'reboot' ? (
                  <span className="badge-warning">Sensible</span>
                ) : (
                  <span className="badge-info">Réversible</span>
                )}
              </div>
              <h2 className="mt-4 text-base font-semibold text-text">{item.title}</h2>
              <p className="mt-2 text-sm leading-relaxed text-muted">{item.description}</p>
              <ul className="mt-4 flex-1 space-y-2 border-t border-border/60 pt-4">
                {item.details.map((detail) => (
                  <li key={detail} className="flex items-start gap-2 text-xs leading-relaxed text-muted">
                    <span className="mt-1.5 h-1 w-1 shrink-0 rounded-full bg-primary" />
                    {detail}
                  </li>
                ))}
              </ul>
              <Button
                variant={item.buttonVariant}
                icon={<Icon size={15} />}
                className="mt-5 w-full"
                disabled={!canManage}
                onClick={() => openDialog(action)}
              >
                {item.buttonLabel}
              </Button>
              {!canManage && (
                <p className="mt-2 text-center text-[11px] text-muted">Permission power.manage requise.</p>
              )}
            </div>
          );
        })}
      </div>

      <Card title="Fonctionnement et sécurité" icon={<ShieldAlert size={16} />}>
        <div className="grid gap-4 md:grid-cols-3">
          <div className="flex items-start gap-3">
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">
              <Clock size={15} />
            </span>
            <div>
              <p className="text-sm font-medium text-text">Opération planifiée</p>
              <p className="mt-0.5 text-xs leading-relaxed text-muted">
                Avec un délai (1 à 60 minutes), l’opération est programmée par <span className="font-mono">shutdown +N</span>.
                Vous pouvez l’annuler à tout moment avant son exécution. À 0 minute, elle est immédiate.
              </p>
            </div>
          </div>
          <div className="flex items-start gap-3">
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">
              <LockKeyhole size={15} />
            </span>
            <div>
              <p className="text-sm font-medium text-text">Mot de passe vérifié</p>
              <p className="mt-0.5 text-xs leading-relaxed text-muted">
                Le mot de passe est vérifié avec Argon2id côté serveur puis oublié : il n’est jamais stocké dans le
                navigateur ni journalisé. Toute tentative est inscrite dans le journal d’audit.
              </p>
            </div>
          </div>
          <div className="flex items-start gap-3">
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">
              <Server size={15} />
            </span>
            <div>
              <p className="text-sm font-medium text-text">Action tracée</p>
              <p className="mt-0.5 text-xs leading-relaxed text-muted">
                NOVA utilise un helper privilégié restreint (nova-power) : l’extinction et le redémarrage ne sont
                possibles que par cette page, jamais par une commande arbitraire.
              </p>
            </div>
          </div>
        </div>
      </Card>

      <div className="flex items-start gap-2 text-xs text-muted">
        <Info size={14} className="mt-0.5 shrink-0" />
        <p>
          Astuce : planifiez l’extinction avec un délai de 5 minutes pour laisser aux joueurs le temps de se
          déconnecter proprement, puis annulez depuis cette page si nécessaire.
        </p>
      </div>

      {/* Confirmation forte */}
      <Modal
        open={activeAction !== null}
        onClose={closeDialog}
        title={config ? `Confirmer : ${config.title}` : ''}
        subtitle="Confirmation forte requise — cette action agit sur la machine Fedora elle-même."
        icon={ConfigIcon ? <ConfigIcon size={18} /> : <AlertTriangle size={18} />}
        size="md"
        footer={
          <>
            <Button variant="secondary" onClick={closeDialog} disabled={submitting}>
              Annuler
            </Button>
            <Button
              variant={config?.buttonVariant ?? 'danger'}
              onClick={() => void submit()}
              loading={submitting}
              disabled={!confirmMatches || !password.trim()}
              icon={ConfigIcon ? <ConfigIcon size={15} /> : undefined}
            >
              {config?.buttonLabel ?? 'Confirmer'}
            </Button>
          </>
        }
      >
        {activeAction && config && (
          <div className="space-y-4">
            <Alert
              tone={activeAction === 'poweroff' ? 'danger' : activeAction === 'reboot' ? 'warning' : 'info'}
              title={config.title}
            >
              {config.description}
            </Alert>

            {activeAction !== 'cancel' ? (
              <div>
                <label className="label" htmlFor="power-delay">
                  Quand exécuter l’opération ?
                </label>
                <select
                  id="power-delay"
                  className="input"
                  value={delayMinutes}
                  onChange={(event) => setDelayMinutes(Number(event.target.value))}
                  disabled={submitting}
                >
                  {DELAY_OPTIONS.map((minutes) => (
                    <option key={minutes} value={minutes}>
                      {minutes === 0 ? 'Immédiatement (0 minute)' : `Dans ${minutes} minute${minutes > 1 ? 's' : ''}`}
                    </option>
                  ))}
                </select>
                {delayMinutes === 0 ? (
                  <p className="mt-2 flex items-start gap-1.5 rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-text">
                    <AlertTriangle size={13} className="mt-0.5 shrink-0 text-danger" />
                    Exécution immédiate : la session sera coupée sans possibilité d’annulation.
                  </p>
                ) : (
                  <p className="mt-2 flex items-start gap-1.5 text-xs text-muted">
                    <CheckCircle2 size={13} className="mt-0.5 shrink-0 text-success" />
                    L’opération sera planifiée dans {delayMinutes} minute{delayMinutes > 1 ? 's' : ''}. Vous pourrez
                    l’annuler depuis cette page (action « Annuler une opération planifiée »).
                  </p>
                )}
              </div>
            ) : (
              <Alert tone="info">
                Annule toute extinction ou redémarrage planifié. Si aucune opération n’est en attente, la commande
                système renverra une erreur sans conséquence.
              </Alert>
            )}

            <div>
              <label className="label" htmlFor="power-confirm-text">
                Texte de confirmation
              </label>
              <input
                id="power-confirm-text"
                className="input font-mono uppercase tracking-wider"
                value={confirmText}
                onChange={(event) => setConfirmText(event.target.value)}
                placeholder={expectedText}
                autoComplete="off"
                spellCheck={false}
                disabled={submitting}
                autoFocus
              />
              <p className="mt-1.5 text-xs text-muted">
                Saisissez exactement <code className="kbd">{expectedText}</code> pour débloquer la confirmation.
              </p>
            </div>

            <Input
              id="power-password"
              type="password"
              label="Mot de passe de votre compte"
              icon={<LockKeyhole size={15} />}
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              placeholder="••••••••••••"
              autoComplete="current-password"
              disabled={submitting}
              hint="Le mot de passe est vérifié côté serveur et n’est jamais conservé."
              onKeyDown={(event) => {
                if (event.key === 'Enter' && confirmMatches && password.trim()) void submit();
              }}
            />

            {!confirmMatches && confirmText.length > 0 && (
              <p className="text-xs text-warning">
                Le texte saisi ne correspond pas à « {expectedText} ».
              </p>
            )}

            {dialogError && (
              <Alert tone="danger" title="Opération refusée">
                {dialogError}
              </Alert>
            )}
          </div>
        )}
      </Modal>
    </div>
  );
}
