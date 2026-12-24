import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { Eye, EyeOff, Maximize2, Minus, Plus } from 'lucide-react';
import { cn } from '../components/ui';
import type { AiNetworkConnection, AiNetworkNeuron, AiNetworkSnapshot } from '../services/ai';
import { formatMetric } from './shared';

interface PositionedNeuron extends AiNetworkNeuron {
  x: number;
  y: number;
  pos: number;
}

interface NetworkGraphProps {
  snapshot: AiNetworkSnapshot;
  height?: number;
  className?: string;
}

interface ViewTransform {
  k: number;
  x: number;
  y: number;
}

function mixColor(base: [number, number, number], target: [number, number, number], t: number): string {
  const amount = Math.max(0, Math.min(1, t));
  const r = Math.round(base[0] + (target[0] - base[0]) * amount);
  const g = Math.round(base[1] + (target[1] - base[1]) * amount);
  const b = Math.round(base[2] + (target[2] - base[2]) * amount);
  return `rgb(${r}, ${g}, ${b})`;
}

/** Canaux RGB d'une variable de thème NOVA, avec repli si le thème n'est pas encore appliqué. */
function tokenChannels(variable: string, fallback: string): [number, number, number] {
  const parse = (raw: string): [number, number, number] | null => {
    const parts = raw
      .trim()
      .replace(/\s+/g, ' ')
      .split(/[\s,]+/)
      .map((part) => Number(part));
    return parts.length >= 3 && parts.slice(0, 3).every((value: number) => Number.isFinite(value))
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

function neuronFill(value: number): string {
  const intensity = Math.min(1, Math.abs(value));
  const base = tokenChannels('--c-border', '34 48 74');
  const target = value >= 0 ? tokenChannels('--c-success', '46 229 157') : tokenChannels('--c-danger', '255 61 87');
  return mixColor(base, target, 0.18 + intensity * 0.82);
}

const LAYER_LABELS: Record<string, string> = { input: 'Entrées', hidden: 'Couche cachée', output: 'Sortie' };

export function NetworkGraph({ snapshot, height = 340, className }: NetworkGraphProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);
  const [transform, setTransform] = useState<ViewTransform>({ k: 1, x: 0, y: 0 });
  const [selected, setSelected] = useState<{ layer: number; pos: number } | null>(null);
  const [showWeights, setShowWeights] = useState(true);
  const dragRef = useRef<{ startX: number; startY: number; originX: number; originY: number; moved: boolean } | null>(null);

  const layout = useMemo(() => {
    const layers = snapshot.layers ?? [];
    const layerCount = Math.max(1, layers.length);
    const maxNeurons = Math.max(1, ...layers.map((layer) => layer.neurons.length));
    const paddingX = 64;
    const paddingY = 44;
    const gapX = 150;
    const gapY = 46;
    const width = Math.max(560, paddingX * 2 + (layerCount - 1) * gapX);
    const heightSvg = Math.max(230, paddingY * 2 + (maxNeurons - 1) * gapY + 20);
    const centerY = heightSvg / 2 + 6;
    const positioned: PositionedNeuron[][] = layers.map((layer, layerIndex) => {
      const x = layerCount === 1 ? width / 2 : paddingX + (layerIndex * (width - paddingX * 2)) / (layerCount - 1);
      const count = layer.neurons.length;
      return layer.neurons.map((neuron, pos) => ({
        ...neuron,
        pos,
        x,
        y: centerY + (pos - (count - 1) / 2) * gapY,
      }));
    });
    return { width, height: heightSvg, positioned, layers };
  }, [snapshot.layers]);

  // Réinitialise la sélection et la vue quand le réseau change de dimensions (nouvel entraînement / modèle).
  const layerSignature = (snapshot.layers ?? []).map((layer) => layer.neurons.length).join('-');
  useEffect(() => {
    setSelected(null);
  }, [layerSignature, snapshot.run_id, snapshot.model_id]);
  useEffect(() => {
    setTransform({ k: 1, x: 0, y: 0 });
  }, [layerSignature, snapshot.run_id, snapshot.model_id]);

  // Zoom à la molette (listener non passif pour pouvoir annuler le défilement de la page).
  useEffect(() => {
    const element = containerRef.current;
    if (!element) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const factor = event.deltaY < 0 ? 1.12 : 1 / 1.12;
      setTransform((prev) => {
        const k = Math.min(4, Math.max(0.45, prev.k * factor));
        const rect = element.getBoundingClientRect();
        const px = event.clientX - rect.left;
        const py = event.clientY - rect.top;
        const ratio = k / prev.k;
        return { k, x: px - (px - prev.x) * ratio, y: py - (py - prev.y) * ratio };
      });
    };
    element.addEventListener('wheel', onWheel, { passive: false });
    return () => element.removeEventListener('wheel', onWheel);
  }, []);

  const maxAbsWeight = useMemo(() => {
    let max = 0;
    for (const connection of snapshot.connections ?? []) max = Math.max(max, Math.abs(connection.weight));
    return max > 1e-9 ? max : 1;
  }, [snapshot.connections]);

  const zoomBy = (factor: number) => {
    setTransform((prev) => {
      const k = Math.min(4, Math.max(0.45, prev.k * factor));
      const ratio = k / prev.k;
      const rect = containerRef.current?.getBoundingClientRect();
      const px = (rect?.width ?? 400) / 2;
      const py = (rect?.height ?? 300) / 2;
      return { k, x: px - (px - prev.x) * ratio, y: py - (py - prev.y) * ratio };
    });
  };

  const onPointerDown = (event: ReactPointerEvent<SVGSVGElement>) => {
    if (event.button !== 0) return;
    dragRef.current = { startX: event.clientX, startY: event.clientY, originX: transform.x, originY: transform.y, moved: false };
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const onPointerMove = (event: ReactPointerEvent<SVGSVGElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    if (Math.abs(dx) + Math.abs(dy) > 3) drag.moved = true;
    setTransform((prev) => ({ ...prev, x: drag.originX + dx, y: drag.originY + dy }));
  };
  const onPointerUp = (event: ReactPointerEvent<SVGSVGElement>) => {
    dragRef.current = null;
    try {
      event.currentTarget.releasePointerCapture(event.pointerId);
    } catch {
      // ignore
    }
  };

  const selectedNeuron = selected ? layout.positioned[selected.layer]?.[selected.pos] ?? null : null;
  const selectedLayer = selected ? snapshot.layers[selected.layer] ?? null : null;
  const incoming: AiNetworkConnection[] = selected ? (snapshot.connections ?? []).filter((c) => c.layer === selected.layer - 1 && c.to === selected.pos) : [];
  const outgoing: AiNetworkConnection[] = selected ? (snapshot.connections ?? []).filter((c) => c.layer === selected.layer && c.from === selected.pos) : [];
  const layerCount = snapshot.layers?.length ?? 0;
  const weightsLabelLimit = 90;

  return (
    <div className={cn('flex flex-col gap-2', className)}>
      <div
        ref={containerRef}
        className="relative w-full overflow-hidden rounded-xl border border-border/70"
        style={{ height, background: 'radial-gradient(circle at 30% 20%, rgb(var(--c-card)) 0%, rgb(var(--c-bg)) 65%)' }}
      >
        <svg
          ref={svgRef}
          className="h-full w-full cursor-grab touch-none active:cursor-grabbing"
          viewBox={`0 0 ${layout.width} ${layout.height}`}
          preserveAspectRatio="xMidYMid meet"
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={onPointerUp}
          role="img"
          aria-label="Visualisation du réseau de neurones"
        >
          <g transform={`translate(${transform.x} ${transform.y}) scale(${transform.k})`}>
            {/* Connexions (poids) */}
            {(snapshot.connections ?? []).map((connection, index) => {
              const source = layout.positioned[connection.layer]?.[connection.from];
              const target = layout.positioned[connection.layer + 1]?.[connection.to];
              if (!source || !target) return null;
              const strength = Math.abs(connection.weight) / maxAbsWeight;
              const positive = connection.weight >= 0;
              const isSelectedLink = selected && ((connection.layer === selected.layer - 1 && connection.to === selected.pos) || (connection.layer === selected.layer && connection.from === selected.pos));
              const dimmed = selected && !isSelectedLink;
              return (
                <line
                  key={`c-${index}`}
                  x1={source.x}
                  y1={source.y}
                  x2={target.x}
                  y2={target.y}
                  stroke={positive ? 'rgb(var(--c-primary))' : 'rgb(var(--c-danger))'}
                  strokeWidth={0.7 + strength * 2.6}
                  strokeOpacity={dimmed ? 0.07 : 0.18 + strength * 0.62}
                  strokeLinecap="round"
                >
                  <title>{`poids ${connection.weight.toFixed(4)} · contribution ${connection.contribution.toFixed(4)}`}</title>
                </line>
              );
            })}

            {/* Valeurs des poids (si peu de connexions) */}
            {showWeights &&
              (snapshot.connections ?? []).length <= weightsLabelLimit &&
              (snapshot.connections ?? []).map((connection, index) => {
                const source = layout.positioned[connection.layer]?.[connection.from];
                const target = layout.positioned[connection.layer + 1]?.[connection.to];
                if (!source || !target) return null;
                if (selected && !((connection.layer === selected.layer - 1 && connection.to === selected.pos) || (connection.layer === selected.layer && connection.from === selected.pos))) return null;
                const midX = (source.x + target.x) / 2;
                const midY = (source.y + target.y) / 2;
                return (
                  <text
                    key={`w-${index}`}
                    x={midX}
                    y={midY - 2}
                    textAnchor="middle"
                    fontSize={8.5}
                    className="pointer-events-none select-none font-mono"
                    fill={connection.weight >= 0 ? 'rgb(var(--c-primary))' : 'rgb(var(--c-danger))'}
                    opacity={selected ? 0.95 : 0.72}
                  >
                    {connection.weight.toFixed(2)}
                  </text>
                );
              })}

            {/* Neurones */}
            {layout.positioned.map((neurons, layerIndex) =>
              neurons.map((neuron) => {
                const isSelected = selected?.layer === layerIndex && selected?.pos === neuron.pos;
                const isLinked = Boolean(
                  selected &&
                    !isSelected &&
                    (layerIndex === selected.layer - 1
                      ? (snapshot.connections ?? []).some((c) => c.layer === layerIndex && c.from === neuron.pos && c.to === selected.pos)
                      : layerIndex === selected.layer + 1
                        ? (snapshot.connections ?? []).some((c) => c.layer === selected.layer && c.from === selected.pos && c.to === neuron.pos)
                        : false),
                );
                return (
                  <g
                    key={`n-${layerIndex}-${neuron.index}`}
                    transform={`translate(${neuron.x} ${neuron.y})`}
                    className="cursor-pointer"
                    opacity={selected && !isSelected && !isLinked ? 0.55 : 1}
                    onPointerDown={(event) => event.stopPropagation()}
                    onClick={(event) => {
                      event.stopPropagation();
                      setSelected(isSelected ? null : { layer: layerIndex, pos: neuron.pos });
                    }}
                  >
                    <circle r={17} fill={neuronFill(neuron.value)} stroke={isSelected ? 'rgb(var(--c-text))' : isLinked ? 'rgb(var(--c-primary))' : 'rgb(var(--c-muted) / 0.35)'} strokeWidth={isSelected ? 2.4 : 1.2}>
                      <title>{`${neuron.label} = ${neuron.value.toFixed(4)} · biais ${neuron.bias.toFixed(4)}`}</title>
                    </circle>
                    <text y={4} textAnchor="middle" fontSize={9.5} fontWeight={600} fill="rgb(var(--c-text))" className="pointer-events-none select-none font-mono">
                      {neuron.value.toFixed(2)}
                    </text>
                    <text y={33} textAnchor="middle" fontSize={10} fill="rgb(var(--c-text) / 0.85)" className="pointer-events-none select-none">
                      {neuron.label}
                    </text>
                    {snapshot.layers[layerIndex].kind !== 'input' && showWeights && (
                      <text y={-24} textAnchor="middle" fontSize={8} fill="rgb(var(--c-muted))" className="pointer-events-none select-none font-mono">
                        b {neuron.bias.toFixed(2)}
                      </text>
                    )}
                  </g>
                );
              }),
            )}

            {/* Titres de couches */}
            {layout.positioned.map((neurons, layerIndex) => {
              const layer = snapshot.layers[layerIndex];
              const x = neurons[0]?.x ?? 0;
              const title = layer.kind === 'hidden' ? `Cachée ${layerIndex}` : LAYER_LABELS[layer.kind] ?? layer.kind;
              return (
                <text key={`title-${layerIndex}`} x={x} y={18} textAnchor="middle" fontSize={10} fontWeight={600} fill="rgb(var(--c-muted))" className="pointer-events-none select-none uppercase tracking-wider">
                  {title} {layer.kind === 'hidden' ? `(${layer.size})` : ''}
                </text>
              );
            })}
          </g>
        </svg>

        {/* Commandes de zoom */}
        <div className="absolute left-2 top-2 flex flex-col gap-1" onPointerDown={(event) => event.stopPropagation()}>
          <button type="button" className="flex h-7 w-7 items-center justify-center rounded-lg border border-border/70 bg-card/85 text-muted backdrop-blur transition-colors hover:text-text" title="Zoom avant" aria-label="Zoom avant" onClick={() => zoomBy(1.2)}>
            <Plus size={13} />
          </button>
          <button type="button" className="flex h-7 w-7 items-center justify-center rounded-lg border border-border/70 bg-card/85 text-muted backdrop-blur transition-colors hover:text-text" title="Zoom arrière" aria-label="Zoom arrière" onClick={() => zoomBy(1 / 1.2)}>
            <Minus size={13} />
          </button>
          <button type="button" className="flex h-7 w-7 items-center justify-center rounded-lg border border-border/70 bg-card/85 text-muted backdrop-blur transition-colors hover:text-text" title="Réinitialiser la vue" aria-label="Réinitialiser la vue" onClick={() => setTransform({ k: 1, x: 0, y: 0 })}>
            <Maximize2 size={12} />
          </button>
          <button
            type="button"
            className={cn('flex h-7 w-7 items-center justify-center rounded-lg border border-border/70 bg-card/85 backdrop-blur transition-colors hover:text-text', showWeights ? 'text-primary' : 'text-muted')}
            title={showWeights ? 'Masquer les valeurs des poids' : 'Afficher les valeurs des poids'}
            aria-label="Afficher ou masquer les poids"
            onClick={() => setShowWeights((value) => !value)}
          >
            {showWeights ? <Eye size={13} /> : <EyeOff size={13} />}
          </button>
        </div>

        {/* Légende */}
        <div className="pointer-events-none absolute bottom-2 right-2 flex flex-col gap-0.5 rounded-lg border border-border/60 bg-card/80 px-2 py-1.5 text-[9.5px] text-muted backdrop-blur">
          <span className="flex items-center gap-1.5">
            <span className="h-0.5 w-4 rounded bg-indigo-400" /> poids positif
          </span>
          <span className="flex items-center gap-1.5">
            <span className="h-0.5 w-4 rounded bg-red-400" /> poids négatif
          </span>
          <span className="flex items-center gap-1.5">
            <span className="h-2 w-2 rounded-full bg-emerald-400" /> activation positive
          </span>
        </div>

        {snapshot.truncated && (
          <div className="pointer-events-none absolute right-2 top-2 rounded-lg border border-warning/30 bg-warning/15 px-2 py-1 text-[10px] text-warning backdrop-blur">
            Affichage limité (20 neurones max par couche)
          </div>
        )}
        <div className="pointer-events-none absolute bottom-2 left-2 rounded-lg border border-border/60 bg-card/80 px-2 py-1 text-[9.5px] text-muted backdrop-blur">
          molette : zoom · glisser : déplacer · clic : sélectionner
        </div>
      </div>

      {/* Détails du neurone sélectionné ou résumé du réseau */}
      <div className="rounded-xl border border-border/70 bg-surface/60 px-3 py-2 text-[11px] leading-relaxed">
        {selectedNeuron && selectedLayer ? (
          <div className="space-y-1.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-semibold text-text">
                {selectedNeuron.label} <span className="font-normal text-muted">· {LAYER_LABELS[selectedLayer.kind] ?? selectedLayer.kind} {selectedLayer.kind === 'hidden' ? selectedLayer.index : ''}</span>
              </span>
              <button type="button" className="text-[10px] text-primary hover:underline" onClick={() => setSelected(null)}>
                Tout le réseau
              </button>
            </div>
            <div className="flex flex-wrap gap-x-4 gap-y-0.5 font-mono text-[10.5px] text-muted">
              <span>valeur <span className="text-text">{formatMetric(selectedNeuron.value, 4)}</span></span>
              <span>biais <span className="text-text">{formatMetric(selectedNeuron.bias, 4)}</span></span>
              <span>activation <span className="text-text">{selectedNeuron.activation}</span></span>
              <span>index {selectedNeuron.index}</span>
            </div>
            {incoming.length > 0 && (
              <div>
                <p className="text-[10px] font-semibold uppercase tracking-wider text-muted">Connexions entrantes</p>
                <div className="mt-0.5 flex flex-wrap gap-1">
                  {incoming
                    .slice()
                    .sort((a, b) => Math.abs(b.weight) - Math.abs(a.weight))
                    .slice(0, 8)
                    .map((c) => (
                      <span key={`in-${c.layer}-${c.from}`} className="rounded-md border border-border/60 bg-card/60 px-1.5 py-0.5 font-mono text-[10px]">
                        {layout.positioned[c.layer]?.[c.from]?.label ?? `#${c.from}`} → poids <span className={c.weight >= 0 ? 'text-indigo-300' : 'text-red-300'}>{c.weight.toFixed(3)}</span> · contrib. {c.contribution.toFixed(3)}
                      </span>
                    ))}
                  {incoming.length > 8 && <span className="text-[10px] text-muted">+ {incoming.length - 8} autre(s)</span>}
                </div>
              </div>
            )}
            {outgoing.length > 0 && (
              <div>
                <p className="text-[10px] font-semibold uppercase tracking-wider text-muted">Connexions sortantes</p>
                <div className="mt-0.5 flex flex-wrap gap-1">
                  {outgoing
                    .slice()
                    .sort((a, b) => Math.abs(b.weight) - Math.abs(a.weight))
                    .slice(0, 8)
                    .map((c) => (
                      <span key={`out-${c.layer}-${c.to}`} className="rounded-md border border-border/60 bg-card/60 px-1.5 py-0.5 font-mono text-[10px]">
                        → {layout.positioned[c.layer + 1]?.[c.to]?.label ?? `#${c.to}`} · poids <span className={c.weight >= 0 ? 'text-indigo-300' : 'text-red-300'}>{c.weight.toFixed(3)}</span>
                      </span>
                    ))}
                  {outgoing.length > 8 && <span className="text-[10px] text-muted">+ {outgoing.length - 8} autre(s)</span>}
                </div>
              </div>
            )}
          </div>
        ) : (
          <div className="space-y-1">
            <p className="text-text">
              <span className="font-semibold">{layerCount} couche(s)</span> · {snapshot.layers.map((layer) => layer.size).join(' → ')} · {snapshot.connections.length} connexion(s) affichée(s)
            </p>
            <p className="font-mono text-[10.5px] text-muted">
              Sortie :{' '}
              {snapshot.outputs && snapshot.outputs.length === 1 && snapshot.labels && snapshot.labels.length === 2 ? (
                <span className="mr-2 text-text">
                  probabilité « {snapshot.labels[1]} » = {formatMetric(snapshot.outputs[0], 4)}
                </span>
              ) : (
                (snapshot.outputs ?? []).map((value, index) => (
                  <span key={index} className="mr-2 text-text">
                    {(snapshot.labels && snapshot.labels[index] ? snapshot.labels[index] : `s${index + 1}`)} = {formatMetric(value, 4)}
                  </span>
                ))
              )}
              {snapshot.target !== null && snapshot.target !== undefined && (
                <span className="ml-1 text-muted">
                  · attendu : <span className="text-success">{String(snapshot.target)}</span>
                </span>
              )}
            </p>
            <p className="text-[10px] text-muted">
              {snapshot.sample_is_normalized ? 'Échantillon normalisé (comme pendant l\'entraînement). ' : ''}
              Cliquez sur un neurone pour afficher ses poids, son biais et ses connexions.
            </p>
          </div>
        )}
      </div>
    </div>
  );
}
