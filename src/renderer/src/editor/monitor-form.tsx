import { Search } from 'lucide-react';
import { useDeferredValue, useEffect, useState } from 'react';
import type { ActionSettings } from '@shared/model';
import type { SensorChoices } from '@shared/protocol';
import { api, errorMessage } from './api';
import { Choice } from './form';

interface Props {
  settings: ActionSettings;
  set: (changes: ActionSettings) => void;
  onError: (message: string) => void;
}

const REFRESH = 2000;
/** Ids of the keys made before version 1.1. */
const OLD_IDS: Record<string, string> = { cpu: 'cpu.load', gpu: 'gpu.load', memory: 'ram.load', gpuTemperature: 'gpu.temp' };
const plain = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

export function MonitorForm({ settings, set, onError }: Props) {
  const [choices, setChoices] = useState<SensorChoices | null>(null);
  const [query, setQuery] = useState('');
  const words = plain(useDeferredValue(query)).split(/\s+/).filter(Boolean);
  const saved = typeof settings['sensor'] === 'string' && settings['sensor'] ? settings['sensor'] : 'all';
  const sensor = OLD_IDS[saved] ?? saved;
  const mode = sensor === 'all' || sensor === 'dashboard' ? sensor : 'one';

  // The values of the list are live too.
  useEffect(() => {
    let isOpen = true;
    let timer = 0;
    const read = () =>
      api.getSensors().then(
        (found) => {
          if (!isOpen) return;
          setChoices(found);
          timer = window.setTimeout(() => void read(), REFRESH);
        },
        (reason: unknown) => isOpen && onError(errorMessage(reason)),
      );
    void read();
    return () => {
      isOpen = false;
      clearTimeout(timer);
    };
  }, [onError]);

  const sensors = choices?.sensors ?? [];
  const found = sensors.filter(({ group, name }) => words.every((word) => plain(`${group} ${name}`).includes(word)));
  const groups = [...new Set(found.map(({ group }) => group))];
  const isMissing = mode === 'one' && choices !== null && !sensors.some(({ id }) => id === sensor);

  return (
    <>
      <Choice
        label="À afficher"
        value={mode}
        options={[['dashboard', 'Tableau'], ['all', 'Jauges'], ['one', 'Un capteur']]}
        onChange={(value) => set({ sensor: value === 'one' ? 'cpu.load' : value, name: '' })}
      />
      {mode === 'dashboard' && (
        <p className="text-xs leading-relaxed text-muted">
          Le tableau de bord demande de la place : choisis au moins 3 × 2 dans « Taille ». Il est fait pour remplir une page entière.
        </p>
      )}
      {mode === 'one' && (
        <div className="flex flex-col gap-2">
          <div className="relative">
            <Search size={15} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted" />
            <input
              type="search"
              aria-label="Chercher un capteur"
              placeholder="Chercher : température, ventilateur…"
              className="control w-full pl-9"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </div>
          {isMissing && <p className="text-xs leading-relaxed text-danger">« {String(settings['name'] || sensor)} » ne donne rien en ce moment.</p>}
          <div role="listbox" aria-label="Capteurs" className="max-h-72 overflow-y-auto rounded-lg bg-ground/45 p-1.5">
            {groups.map((group) => (
              <div key={group} role="group" aria-label={group} className="mb-1.5">
                <p className="px-2 py-1 text-xs font-semibold text-muted">{group}</p>
                {found.filter((other) => other.group === group).map(({ id, name, text }) => (
                  <button
                    key={id}
                    type="button"
                    role="option"
                    aria-selected={id === sensor}
                    className="flex min-h-8 w-full items-baseline justify-between gap-3 rounded-md px-2 py-1 text-left hover:bg-raised/60 aria-selected:bg-raised aria-selected:font-semibold"
                    onClick={() => set({ sensor: id, name })}
                  >
                    <span className="min-w-0 truncate" title={name}>{name}</span>
                    <span className="shrink-0 text-muted tabular-nums">{text}</span>
                  </button>
                ))}
              </div>
            ))}
            {choices && found.length === 0 && <p className="px-2 py-3 text-muted">Aucun capteur trouvé.</p>}
          </div>
        </div>
      )}
      {choices && <ProcessorAccess access={choices.processor} onChanged={() => void api.getSensors().then(setChoices)} onError={onError} />}
      {choices && <HwinfoHelp sharing={choices.hwinfo} isOpen={choices.processor === 'unsupported' && choices.hwinfo === 'none'} />}
      <p className="text-xs leading-relaxed text-muted">Un appui ouvre le gestionnaire des tâches.</p>
    </>
  );
}

interface AccessProps {
  access: SensorChoices['processor'];
  onChanged: () => void;
  onError: (message: string) => void;
}

/** The temperature and the power of the processor, read by Decklet itself. */
function ProcessorAccess({ access, onChanged, onError }: AccessProps) {
  const [isBusy, setIsBusy] = useState(false);
  if (access === 'unsupported') return null;
  const change = async (enabled: boolean) => {
    setIsBusy(true);
    try {
      await api.setProcessorAccess(enabled);
    } catch (reason) {
      onError(errorMessage(reason));
    } finally {
      setIsBusy(false);
      onChanged();
    }
  };
  return (
    <section aria-label="Température du processeur" className="flex flex-col gap-2 rounded-lg bg-raised px-3 py-2.5 text-xs leading-relaxed">
      <p className="font-semibold">Température et puissance du processeur</p>
      {access === 'ready' ? (
        <div className="flex items-center justify-between gap-3">
          <p className="text-muted">Lues par Decklet, sans autre programme.</p>
          <button type="button" className="control shrink-0" disabled={isBusy} onClick={() => void change(false)}>Arrêter</button>
        </div>
      ) : access === 'noDriver' ? (
        <>
          <p className="text-muted">Il faut d’abord installer PawnIO, un pilote libre et signé. Reviens ici ensuite.</p>
          <button type="button" className="control self-start" onClick={() => void api.openDriverPage().catch((reason: unknown) => onError(errorMessage(reason)))}>
            Ouvrir la page de PawnIO
          </button>
        </>
      ) : (
        <>
          <p className="text-muted">
            {access === 'old'
              ? 'Une version plus récente est prête. Windows va demander ton accord.'
              : 'Decklet peut les lire avec le pilote PawnIO, sans laisser HWiNFO ouvert. Windows va demander ton accord, une seule fois.'}
          </p>
          <button type="button" className="control self-start font-semibold" disabled={isBusy} onClick={() => void change(true)}>
            {isBusy ? 'Un instant…' : access === 'old' ? 'Mettre à jour' : 'Activer'}
          </button>
        </>
      )}
    </section>
  );
}

const STATES: Record<SensorChoices['hwinfo'], string> = {
  none: 'Ventilateurs, tensions… avec HWiNFO',
  some: 'HWiNFO partage les capteurs cochés',
  all: 'HWiNFO partage tous ses capteurs',
};

function HwinfoHelp({ sharing, isOpen }: { sharing: SensorChoices['hwinfo']; isOpen: boolean }) {
  return (
    <details className="rounded-lg bg-raised px-3 py-2 text-xs leading-relaxed" open={isOpen}>
      <summary className="cursor-pointer font-semibold">{STATES[sharing]}</summary>
      <p className="mt-2 text-muted">
        Il donne tous les autres capteurs du PC, tant qu’il reste ouvert. Deux façons de les partager :
      </p>
      <ul className="mt-1.5 flex list-disc flex-col gap-1.5 pl-4 text-muted">
        <li>
          <strong className="text-ink">Sans limite :</strong> dans la fenêtre des capteurs, clique sur la roue dentée, onglet « HWiNFO Gadget ».
          Active-le, puis coche chaque capteur voulu.
        </li>
        <li>
          <strong className="text-ink">Tout d’un coup :</strong> dans les réglages, coche le partage de la mémoire (« Shared Memory Support »). La version gratuite l’arrête après 12 heures.
        </li>
      </ul>
    </details>
  );
}
