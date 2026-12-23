import { Plus, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ActionSettings } from '@shared/model';
import { findDevice, type DiscordState, type Named, type SoundChoices } from '@shared/protocol';
import { api, errorMessage } from './api';
import { Choice, Field } from './form';

const MAX_CHANNELS = 6;

interface FormProps {
  settings: ActionSettings;
  /** Changes some settings, and keeps the others. */
  set: (changes: ActionSettings) => void;
  discord: DiscordState | null;
  onError: (message: string) => void;
}

/** Volume to act on. Mirrors `Target` in `src-tauri/src/pc/mod.rs`. */
interface Target {
  target: string;
  app?: string;
  /** Of a person on Discord. */
  id?: string;
  name?: string;
}

function useSoundChoices(onError: (message: string) => void): SoundChoices | null {
  const [choices, setChoices] = useState<SoundChoices | null>(null);
  useEffect(() => {
    api.getSoundChoices().then(setChoices, (reason: unknown) => onError(errorMessage(reason)));
  }, [onError]);
  return choices;
}

/** The forms of the actions about sound, music and sensors. Null for any other action. */
export function SoundSettings({ actionId, ...props }: FormProps & { actionId: string }) {
  switch (actionId) {
    case 'decklet.audio.mixer':
      return <MixerForm {...props} />;
    case 'decklet.audio.volume':
      return <VolumeForm {...props} />;
    case 'decklet.audio.device':
      return <DeviceForm {...props} />;
    case 'decklet.media.player':
    case 'decklet.media.control':
      return <MusicForm {...props} hasCommand={actionId === 'decklet.media.control'} />;
    case 'decklet.time.timer':
      return <TimerForm {...props} />;
    case 'decklet.system.monitor':
      return <MonitorForm {...props} />;
    default:
      return null;
  }
}

const text = (settings: ActionSettings, name: string, fallback = '') => {
  const value = settings[name];
  return typeof value === 'string' ? value : fallback;
};

function MixerForm({ settings, set, discord, onError }: FormProps) {
  const choices = useSoundChoices(onError);
  const channels = (Array.isArray(settings['channels']) ? settings['channels'] : []) as Target[];
  const change = (next: Target[]) => set({ channels: next });
  return (
    <>
      {channels.map((channel, index) => (
        <fieldset key={index} className="flex min-w-0 flex-col gap-2 rounded-lg bg-ground/45 p-3">
          <legend className="sr-only">Curseur {index + 1}</legend>
          <div className="flex gap-1">
            <TargetSelect
              label={`Curseur ${index + 1}`}
              value={channel}
              apps={choices?.apps}
              people={discord?.people ?? []}
              onChange={(target) => change(channels.with(index, target))}
            />
            <button
              type="button"
              className="icon-button"
              aria-label={`Enlever le curseur ${index + 1}`}
              title="Enlever"
              disabled={channels.length === 1}
              onClick={() => change(channels.toSpliced(index, 1))}
            >
              <X size={16} />
            </button>
          </div>
          <input
            className="control"
            aria-label={`Nom du curseur ${index + 1}`}
            placeholder={`Nom : ${defaultName(channel)}`}
            maxLength={24}
            value={channel.name ?? ''}
            onChange={(event) => change(channels.with(index, { ...channel, name: event.target.value }))}
          />
        </fieldset>
      ))}
      <button
        type="button"
        className="control flex items-center justify-center gap-2"
        disabled={channels.length >= MAX_CHANNELS}
        onClick={() => change([...channels, { target: 'master' }])}
      >
        <Plus size={16} /> Ajouter un curseur
      </button>
      <p className="text-xs leading-relaxed text-muted">
        Glisse un curseur pour régler le volume. Touche son nom pour couper ou remettre le son.
      </p>
    </>
  );
}

function VolumeForm({ settings, set, onError }: FormProps) {
  const choices = useSoundChoices(onError);
  const change = text(settings, 'change', 'up');
  const amount = typeof settings['amount'] === 'number' ? settings['amount'] : 5;
  return (
    <>
      <Field label="Son à régler">
        <span className="flex">
          <TargetSelect label="Son à régler" value={settings as unknown as Target} apps={choices?.apps} onChange={(target) => set({ app: '', name: '', ...target })} />
        </span>
      </Field>
      <Choice
        label="Effet"
        value={change}
        options={[['up', 'Monter'], ['down', 'Baisser'], ['set', 'Mettre à'], ['mute', 'Couper']]}
        onChange={(value) => set({ change: value })}
      />
      {change !== 'mute' && (
        <Field label={change === 'set' ? 'Volume (%)' : 'De combien (%)'}>
          <input
            type="number"
            min={0}
            max={100}
            className="control"
            value={amount}
            onChange={(event) => set({ amount: Math.min(100, Math.max(0, event.target.valueAsNumber || 0)) })}
          />
        </Field>
      )}
    </>
  );
}

function DeviceForm({ settings, set, onError }: FormProps) {
  const choices = useSoundChoices(onError);
  const side = text(settings, 'side', 'output');
  const devices = side === 'input' ? choices?.inputs : choices?.outputs;
  const select = (idName: string, deviceName: string, label: string, empty: string) => {
    const saved = text(settings, idName);
    const id = (saved && devices && findDevice(devices, saved, text(settings, deviceName))?.id) || saved;
    const isMissing = id && devices && !devices.some((device) => device.id === id);
    return (
      <Field label={label}>
        <select
          className="control"
          disabled={!choices}
          value={id}
          onChange={(event) => set({ [idName]: event.target.value, [deviceName]: devices?.find((device) => device.id === event.target.value)?.name ?? '' })}
        >
          <option value="">{empty}</option>
          {isMissing && <option value={id}>{text(settings, deviceName)} (débranché)</option>}
          {devices?.map((device) => <option key={device.id} value={device.id}>{device.name}</option>)}
        </select>
      </Field>
    );
  };
  return (
    <>
      <Choice
        label="Sens"
        value={side}
        options={[['output', 'Sortie'], ['input', 'Micro']]}
        onChange={(value) => set({ side: value, deviceId: '', deviceName: '', otherId: '', otherName: '' })}
      />
      {select('deviceId', 'deviceName', side === 'input' ? 'Micro' : 'Sortie', 'Choisir…')}
      {select('otherId', 'otherName', 'Revenir à (facultatif)', 'Rien')}
      <p className="text-xs leading-relaxed text-muted">Avec deux périphériques, chaque appui passe de l’un à l’autre. Un appareil USB est reconnu même si Windows change son numéro.</p>
    </>
  );
}

function MusicForm({ settings, set, onError, hasCommand }: FormProps & { hasCommand: boolean }) {
  const choices = useSoundChoices(onError);
  const app = text(settings, 'app');
  const players = [...new Set([...(choices?.players ?? []), ...(app ? [app] : [])])];
  return (
    <>
      {hasCommand && (
        <Choice
          label="Commande"
          value={text(settings, 'command', 'toggle')}
          options={[['previous', 'Précédent'], ['toggle', 'Lecture'], ['next', 'Suivant']]}
          onChange={(command) => set({ command })}
        />
      )}
      <Field label="Application">
        <select className="control" disabled={!choices} value={app} onChange={(event) => set({ app: event.target.value })}>
          <option value="">Celle qui joue</option>
          {players.map((id) => <option key={id} value={id}>Toujours {playerName(id)}</option>)}
        </select>
      </Field>
      <p className="text-xs leading-relaxed text-muted">
        Une application apparaît dans la liste quand elle est ouverte et qu’elle joue. {hasCommand ? '' : 'Agrandis la touche pour avoir les boutons précédent et suivant.'}
      </p>
    </>
  );
}

function TimerForm({ settings, set }: FormProps) {
  const total = typeof settings['seconds'] === 'number' ? settings['seconds'] : 300;
  const kind = text(settings, 'kind', 'timer');
  const parts: [string, number, number][] = [['Heures', 3600, 23], ['Minutes', 60, 59], ['Secondes', 1, 59]];
  return (
    <>
      <Choice label="Type" value={kind} options={[['timer', 'Minuteur'], ['stopwatch', 'Chronomètre']]} onChange={(value) => set({ kind: value })} />
      {kind === 'timer' && (
        <>
          <div className="grid grid-cols-3 gap-2">
            {parts.map(([name, unit, max]) => {
              const value = Math.floor(total / unit) % (max + 1);
              return (
                <Field key={name} label={name}>
                  <input
                    type="number"
                    min={0}
                    max={max}
                    className="control min-w-0"
                    value={value}
                    onChange={(event) => {
                      const next = Math.min(max, Math.max(0, event.target.valueAsNumber || 0));
                      set({ seconds: Math.max(1, total + (next - value) * unit) });
                    }}
                  />
                </Field>
              );
            })}
          </div>
          <label className="flex items-center gap-2">
            <input type="checkbox" className="size-4 accent-accent" checked={settings['sound'] !== false} onChange={(event) => set({ sound: event.target.checked })} />
            Sonner à la fin
          </label>
        </>
      )}
      <p className="text-xs leading-relaxed text-muted">Un appui lance ou met en pause. Un appui long remet à zéro.</p>
    </>
  );
}

const SENSORS: [string, string][] = [
  ['all', 'Tout'],
  ['cpu', 'Processeur'],
  ['gpu', 'Carte graphique'],
  ['gpuTemperature', 'Température de la carte graphique'],
  ['memory', 'Mémoire'],
];

function MonitorForm({ settings, set }: FormProps) {
  return (
    <>
      <Field label="À afficher">
        <select className="control" value={text(settings, 'sensor', 'all')} onChange={(event) => set({ sensor: event.target.value })}>
          {SENSORS.map(([value, name]) => <option key={value} value={value}>{name}</option>)}
        </select>
      </Field>
      <p className="text-xs leading-relaxed text-muted">Un appui ouvre le gestionnaire des tâches.</p>
    </>
  );
}

interface TargetSelectProps {
  label: string;
  value: Target;
  apps: Named[] | undefined;
  /** Those in the voice channel. Absent when Discord people make no sense here. */
  people?: Named[];
  onChange: (target: Target) => void;
}

function TargetSelect({ label, value: { target, app = '', id: personId = '', name = '' }, apps = [], people, onChange }: TargetSelectProps) {
  const isAway = target === 'person' && personId !== '' && !people?.some(({ id }) => id === personId);
  const isMissing = target === 'app' && !apps.some(({ id }) => id.toLowerCase() === app.toLowerCase());
  const current = target === 'app' ? `app:${apps.find(({ id }) => id.toLowerCase() === app.toLowerCase())?.id ?? app}` : target === 'person' ? `person:${personId}` : target;
  return (
    <select
      aria-label={label}
      className="control min-w-0 flex-1"
      value={current}
      onChange={(event) => {
        const value = event.target.value;
        if (value.startsWith('person:')) {
          const id = value.slice(7);
          return onChange({ target: 'person', id, name: id && (people?.find((person) => person.id === id)?.name ?? name) });
        }
        if (!value.startsWith('app:')) return onChange({ target: value });
        const id = value.slice(4);
        onChange({ target: 'app', app: id, name: apps.find((other) => other.id === id)?.name ?? name });
      }}
    >
      <option value="master">Tout le PC</option>
      <option value="front">Le jeu ou l’application au premier plan</option>
      <option value="microphone">Micro</option>
      <optgroup label="Applications qui jouent du son">
        {isMissing && <option value={`app:${app}`}>{name || app} (fermée)</option>}
        {apps.map(({ id, name: appName }) => <option key={id} value={`app:${id}`}>{appName}</option>)}
      </optgroup>
      {people && (
        <optgroup label="Personnes dans ton salon Discord">
          <option value="person:">La première personne du salon</option>
          {isAway && <option value={`person:${personId}`}>{name || 'Personne'} (absente)</option>}
          {people.map(({ id, name: personName }) => <option key={id} value={`person:${id}`}>{personName}</option>)}
        </optgroup>
      )}
    </select>
  );
}

const defaultName = ({ target, app = '' }: Target) =>
  ({ master: 'PC', microphone: 'Micro', front: 'Jeu', person: 'Ami' })[target] ?? app.replace(/\.exe$/i, '');

/** Windows only gives an identifier, such as "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App". */
function playerName(id: string): string {
  const known: [RegExp, string][] = [
    [/AppleMusic/i, 'Apple Music'], [/iTunes/i, 'iTunes'], [/Spotify/i, 'Spotify'], [/MSEdge/i, 'Microsoft Edge'],
    [/Chrome/i, 'Google Chrome'], [/^308046B0AF4A39CB/, 'Firefox'], [/vlc/i, 'VLC'],
  ];
  return known.find(([pattern]) => pattern.test(id))?.[1] ?? id.replace(/!.*$/, '').replace(/_[a-z0-9]{13}$/, '').replace(/\.exe$/i, '').split('.').at(-1) ?? id;
}
