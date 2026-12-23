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
      {choices && <HwinfoHelp sharing={choices.hwinfo} />}
      <p className="text-xs leading-relaxed text-muted">Un appui ouvre le gestionnaire des tâches.</p>
    </>
  );
}

const STATES: Record<SensorChoices['hwinfo'], string> = {
  none: 'HWiNFO ne partage rien',
  some: 'HWiNFO partage les capteurs cochés',
  all: 'HWiNFO partage tous ses capteurs',
};

function HwinfoHelp({ sharing }: { sharing: SensorChoices['hwinfo'] }) {
  return (
    <details className="rounded-lg bg-raised px-3 py-2 text-xs leading-relaxed" open={sharing === 'none'}>
      <summary className="cursor-pointer font-semibold">{STATES[sharing]}</summary>
      <p className="mt-2 text-muted">
        Il donne la température du processeur et tous les autres capteurs. Deux façons de les partager :
      </p>
      <ul className="mt-1.5 flex list-disc flex-col gap-1.5 pl-4 text-muted">
        <li>
          <strong className="text-ink">Sans limite :</strong> dans la fenêtre des capteurs, clique sur la roue dentée, onglet « HWiNFO Gadget ».
          Active-le, puis coche chaque capteur voulu. Pour le tableau de bord, dans le bloc du processeur qui finit par « Enhanced » :
          « CPU Entier » et « Consommation d’énergie totale » (« CPU Package » et « CPU Package Power » en anglais).
        </li>
        <li>
          <strong className="text-ink">Tout d’un coup :</strong> dans les réglages, coche le partage de la mémoire (« Shared Memory Support »). La version gratuite l’arrête après 12 heures.
        </li>
      </ul>
    </details>
  );
}
