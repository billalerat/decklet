import { useEffect, useState } from 'react';
import type { ActionSettings, Key } from '@shared/model';
import type { DiscordSound, DiscordState, Named } from '@shared/protocol';
import { api, errorMessage, type Dispatch } from './api';
import { DiscordDialog, DISCORD_STATUS } from './discord-dialog';
import { Choice, Field } from './form';

interface Props {
  discord: DiscordState | null;
  pageId: string;
  position: string;
  keyData: Key;
  dispatch: Dispatch;
  onError: (message: string) => void;
}

/** Settings of the Discord actions. Names are those of `src-tauri/src/actions/discord.rs`. */
export function DiscordSettings({ discord, pageId, position, keyData, dispatch, onError }: Props) {
  const [isOpen, setIsOpen] = useState(false);
  const [draft, setDraft] = useState<ActionSettings>(keyData.settings);
  if (!discord) return null;

  const set = (changes: ActionSettings) => {
    const settings = { ...draft, ...changes };
    setDraft(settings);
    dispatch({ type: 'key.update', pageId, position, patch: { settings } });
  };
  const text = (name: string, fallback: string) => {
    const value = draft[name];
    return typeof value === 'string' && value ? value : fallback;
  };
  const isConnected = discord.link === 'connected';

  return (
    <>
      <div className="flex items-center justify-between gap-3 rounded-md bg-ground px-3 py-2">
        <span className="min-w-0 truncate text-xs text-muted">
          {isConnected ? `Connecté : ${discord.user}` : DISCORD_STATUS[discord.link]}
        </span>
        <button
          type="button"
          className={isConnected ? 'text-xs text-muted underline hover:text-ink' : 'control shrink-0 border-accent text-accent'}
          onClick={() => setIsOpen(true)}
        >
          {isConnected ? 'Gérer' : 'Connecter Discord'}
        </button>
      </div>
      {isOpen && <DiscordDialog discord={discord} onClose={() => setIsOpen(false)} />}
      <Form actionId={keyData.actionId} {...{ draft, discord, set, text, onError }} />
    </>
  );
}

interface FormProps {
  actionId: string;
  draft: ActionSettings;
  discord: DiscordState;
  set: (changes: ActionSettings) => void;
  text: (name: string, fallback: string) => string;
  onError: (message: string) => void;
}

const SWITCHES: Record<string, [string, string][]> = {
  'decklet.discord.mute': [['toggle', 'Basculer'], ['on', 'Couper'], ['off', 'Activer']],
  'decklet.discord.deafen': [['toggle', 'Basculer'], ['on', 'Couper'], ['off', 'Activer']],
  'decklet.discord.voiceMode': [['toggle', 'Basculer'], ['on', 'Appuyer'], ['off', 'Détection']],
};

function Form({ actionId, draft, discord, set, text, onError }: FormProps) {
  const switches = SWITCHES[actionId];
  if (switches) {
    return <Choice label="Effet" value={text('mode', 'toggle')} options={switches} onChange={(mode) => set({ mode })} />;
  }

  const target = text('target', 'output') === 'input' ? 'input' : 'output';

  if (actionId === 'decklet.discord.volume') {
    const change = text('change', 'up');
    const max = change === 'set' && target === 'output' ? 200 : 100;
    return (
      <>
        <Choice label="Volume à régler" value={target} options={[['output', 'Son'], ['input', 'Micro']]} onChange={(value) => set({ target: value })} />
        <Choice label="Effet" value={change} options={[['up', 'Monter'], ['down', 'Baisser'], ['set', 'Fixer']]} onChange={(value) => set({ change: value })} />
        <Field label={change === 'set' ? 'Volume (%)' : 'De combien (%)'}>
          <input
            type="number"
            min={change === 'set' ? 0 : 1}
            max={max}
            className="control"
            defaultValue={typeof draft['amount'] === 'number' ? draft['amount'] : 10}
            onChange={({ target: { valueAsNumber } }) => {
              if (Number.isFinite(valueAsNumber)) set({ amount: Math.min(max, Math.max(0, valueAsNumber)) });
            }}
          />
        </Field>
      </>
    );
  }

  if (actionId === 'decklet.discord.person') {
    const change = text('change', 'up');
    return (
      <>
        <NamedSelect
          label="Personne"
          value={text('personId', '')}
          name={text('personName', '')}
          options={discord.people}
          onChange={({ id, name }) => set({ personId: id, personName: name })}
        />
        {discord.link === 'connected' && discord.people.length === 0 && (
          <p className="text-xs leading-relaxed text-muted">
            Rejoins un salon vocal avec cette personne pour la voir dans la liste.
          </p>
        )}
        <Choice
          label="Effet"
          value={change}
          options={[['up', 'Monter'], ['down', 'Baisser'], ['set', 'Fixer'], ['mute', 'Couper']]}
          onChange={(value) => set({ change: value })}
        />
        {change !== 'mute' && (
          <Field label={change === 'set' ? 'Volume (%)' : 'De combien (%)'}>
            <input
              type="number"
              min={0}
              max={200}
              className="control"
              defaultValue={typeof draft['amount'] === 'number' ? draft['amount'] : 10}
              onChange={({ target: { valueAsNumber } }) => {
                if (Number.isFinite(valueAsNumber)) set({ amount: Math.min(200, Math.max(0, valueAsNumber)) });
              }}
            />
          </Field>
        )}
      </>
    );
  }

  if (actionId === 'decklet.discord.screen') return <ScreenForm {...{ draft, discord, set, text, onError }} />;

  if (actionId === 'decklet.discord.camera') {
    return <Permission discord={discord} isAllowed={discord.canUseCamera} onError={onError} />;
  }

  if (actionId === 'decklet.discord.sound') return <SoundForm {...{ discord, set, text, onError }} />;

  if (actionId === 'decklet.discord.device') {
    const devices = discord.voice?.[target].devices ?? [];
    return (
      <>
        <Choice
          label="Type de périphérique"
          value={target}
          options={[['output', 'Son'], ['input', 'Micro']]}
          onChange={(value) => set({ target: value, deviceId: '', deviceName: '' })}
        />
        <NamedSelect
          label="Périphérique"
          value={text('deviceId', '')}
          name={text('deviceName', '')}
          options={devices}
          onChange={({ id, name }) => set({ deviceId: id, deviceName: name })}
        />
      </>
    );
  }

  return <ChannelForm {...{ discord, set, text, onError }} />;
}

interface PermissionProps {
  discord: DiscordState;
  isAllowed: boolean;
  onError: (message: string) => void;
}

/** For accounts connected without the permissions that Discord does not document. */
function Permission({ discord, isAllowed, onError }: PermissionProps) {
  if (discord.link !== 'connected' || isAllowed) return null;
  const allow = () => void api.loginDiscord().catch((reason: unknown) => onError(errorMessage(reason)));
  return (
    <div className="flex flex-col gap-2 rounded-md bg-ground px-3 py-2">
      <p className="text-xs leading-relaxed text-muted">
        Discord doit encore l’autoriser. Clique, puis accepte la demande affichée dans Discord.
      </p>
      <button type="button" className="control border-accent text-accent" onClick={allow}>Autoriser</button>
    </div>
  );
}

const SCREEN_HELP: Record<string, string> = {
  ask: 'Discord te demande quoi partager.',
  screen: 'Partage cet écran sans rien demander. Les numéros sont ceux de la fenêtre de partage de Discord.',
  front: 'Partage la dernière application utilisée avant Decklet.',
};

function ScreenForm({ draft, discord, set, text, onError }: Omit<FormProps, 'actionId'>) {
  const [count, setCount] = useState(1);
  const source = text('source', 'ask');
  const screen = typeof draft['screen'] === 'number' ? draft['screen'] : 1;

  useEffect(() => {
    api.screenCount().then(setCount, (reason: unknown) => onError(errorMessage(reason)));
  }, [onError]);

  return (
    <>
      <Permission discord={discord} isAllowed={discord.canShareScreen} onError={onError} />
      <Choice
        label="Quoi partager"
        value={source}
        options={[['ask', 'Choisir'], ['screen', 'Écran'], ['front', 'Application']]}
        onChange={(value) => set({ source: value })}
      />
      {source === 'screen' && (
        <Field label="Écran à partager">
          <select className="control" value={screen} onChange={(event) => set({ screen: Number(event.target.value) })}>
            {Array.from({ length: Math.max(count, screen) }, (_, index) => index + 1).map((number) => (
              <option key={number} value={number}>Écran {number}</option>
            ))}
          </select>
        </Field>
      )}
      <p className="text-xs leading-relaxed text-muted">{SCREEN_HELP[source]} Un second appui arrête le partage.</p>
    </>
  );
}

function SoundForm({ discord, set, text, onError }: Pick<FormProps, 'discord' | 'set' | 'text' | 'onError'>) {
  const [sounds, setSounds] = useState<DiscordSound[]>([]);
  const isConnected = discord.link === 'connected';

  useEffect(() => {
    if (!isConnected) return;
    let cancelled = false;
    api.discordSounds().then(
      (list) => !cancelled && setSounds(list),
      (reason: unknown) => onError(errorMessage(reason)),
    );
    return () => {
      cancelled = true;
    };
  }, [isConnected, onError]);

  return (
    <NamedSelect
      label="Son"
      value={text('soundId', '')}
      name={text('soundName', '')}
      options={sounds}
      onChange={({ id, name }) => {
        const guildId = sounds.find((sound) => sound.id === id)?.guildId ?? '0';
        set({ soundId: id, soundName: name, guildId });
      }}
    />
  );
}

function ChannelForm({ discord, set, text, onError }: Pick<FormProps, 'discord' | 'set' | 'text' | 'onError'>) {
  const [servers, setServers] = useState<Named[]>([]);
  const [channels, setChannels] = useState<Named[]>([]);
  const mode = text('mode', 'join');
  const guildId = text('guildId', '');
  const isConnected = discord.link === 'connected';

  useEffect(() => {
    if (!isConnected) return;
    let cancelled = false;
    api.discordServers().then(
      (list) => !cancelled && setServers(list),
      (reason: unknown) => onError(errorMessage(reason)),
    );
    return () => {
      cancelled = true;
    };
  }, [isConnected, onError]);

  useEffect(() => {
    setChannels([]);
    if (!isConnected || !guildId) return;
    let cancelled = false;
    api.discordChannels(guildId).then(
      (list) => !cancelled && setChannels(list),
      (reason: unknown) => onError(errorMessage(reason)),
    );
    return () => {
      cancelled = true;
    };
  }, [isConnected, guildId, onError]);

  return (
    <>
      <Choice label="Effet" value={mode} options={[['join', 'Rejoindre'], ['leave', 'Quitter']]} onChange={(value) => set({ mode: value })} />
      {mode === 'join' && (
        <>
          <NamedSelect
            label="Serveur"
            value={guildId}
            name={text('guildName', '')}
            options={servers}
            onChange={({ id, name }) => set({ guildId: id, guildName: name, channelId: '', channelName: '' })}
          />
          <NamedSelect
            label="Salon vocal"
            value={text('channelId', '')}
            name={text('channelName', '')}
            options={channels}
            onChange={({ id, name }) => set({ channelId: id, channelName: name })}
          />
          <p className="text-xs text-muted">Un second appui quitte le salon.</p>
        </>
      )}
    </>
  );
}

interface NamedSelectProps {
  label: string;
  value: string;
  /** Saved with the key, to show something while Discord is closed. */
  name: string;
  options: Named[];
  onChange: (option: Named) => void;
}

function NamedSelect({ label, value, name, options, onChange }: NamedSelectProps) {
  return (
    <Field label={label}>
      <select
        className="control"
        value={value}
        onChange={(event) => {
          const option = options.find(({ id }) => id === event.target.value);
          if (option) onChange(option);
        }}
      >
        <option value="" disabled>Choisir…</option>
        {value && !options.some(({ id }) => id === value) && <option value={value}>{name || value}</option>}
        {options.map((option) => <option key={option.id} value={option.id}>{option.name}</option>)}
      </select>
    </Field>
  );
}
