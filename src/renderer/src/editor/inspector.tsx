import { ImagePlus, Play, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { isBuiltin, isDiscord, listActions } from '@shared/actions';
import type { DeckState, Icon, Key, KeyPatch } from '@shared/model';
import type { DiscordState, Outcome } from '@shared/protocol';
import { KeyFace } from '../components/key-face';
import { usePresentation } from '../components/use-presentation';
import { ActionSettingsForm } from './action-settings';
import { DiscordSettings } from './discord-settings';
import { PluginSettings } from './plugin-settings';
import { api, editorImageUrl, errorMessage, type Dispatch } from './api';

interface Props {
  state: DeckState;
  discord: DiscordState | null;
  pageId: string;
  position: string | null;
  keyData: Key | undefined;
  lastResult: { outcome: Outcome; message: string } | null;
  dispatch: Dispatch;
  onError: (message: string) => void;
}

const EMOJIS = ['🎬', '🎙️', '🔇', '🎵', '💡', '🎮', '💻', '📷', '⏯️', '⏭️', '🔒', '⭐'];

export function Inspector(props: Props) {
  return (
    <aside aria-label="Réglages de la touche" className="w-96 shrink-0 overflow-y-auto border-l border-line bg-panel p-4">
      {props.keyData && props.position ? (
        <KeyForm {...props} position={props.position} keyData={props.keyData} />
      ) : (
        <p className="mt-10 text-center leading-relaxed text-muted">
          {props.position ? 'Case vide. Choisis une action à gauche.' : 'Sélectionne une touche pour la modifier.'}
        </p>
      )}
    </aside>
  );
}

function KeyForm({ state, discord, lastResult, pageId, position, keyData, dispatch, onError }: Props & { position: string; keyData: Key }) {
  // Local drafts: waiting for the round trip to the core would move the caret.
  const [title, setTitle] = useState(keyData.title);
  const [emoji, setEmoji] = useState(keyData.icon.kind === 'emoji' ? keyData.icon.value : '');

  const { actions: pluginActions } = usePresentation();
  const actions = listActions(pluginActions);
  const pluginAction = pluginActions.find((action) => action.id === keyData.actionId);
  const canSetTitle = pluginAction?.userTitleEnabled ?? true;

  const update = (patch: KeyPatch) =>
    dispatch({ type: 'key.update', pageId, position, patch });

  const setIcon = (icon: Icon) => {
    setEmoji(icon.kind === 'emoji' ? icon.value : '');
    update({ icon });
  };

  const pickImage = async () => {
    try {
      const file = await api.pickImage();
      if (file) setIcon({ kind: 'image', file });
    } catch (reason) {
      onError(errorMessage(reason));
    }
  };

  // The outcome comes back as an event, like for any other press.
  const test = () => void api.testKey(pageId, position).catch(() => undefined);

  return (
    <div className="flex flex-col gap-5">
      <div className="mx-auto size-28">
        <KeyFace keyData={keyData} imageUrl={editorImageUrl} />
      </div>

      <label className="flex flex-col gap-1.5">
        <span className="text-xs text-muted">Action</span>
        <select
          className="control"
          value={keyData.actionId}
          onChange={(event) => dispatch({ type: 'key.assign', pageId, position, actionId: event.target.value })}
        >
          {!actions.some((action) => action.id === keyData.actionId) && (
            <option value={keyData.actionId}>{pluginAction?.name ?? 'Plugin absent'}</option>
          )}
          {actions.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
        </select>
      </label>

      <section aria-label="Réglages de l’action" className="flex flex-col gap-3">
        {isDiscord(keyData.actionId) ? (
          <DiscordSettings {...{ discord, pageId, position, keyData, dispatch, onError }} />
        ) : isBuiltin(keyData.actionId) ? (
          <ActionSettingsForm {...{ state, pageId, position, keyData, dispatch, onError }} />
        ) : pluginAction ? (
          pluginAction.hasInspector && <PluginSettings keyId={keyData.id} name={pluginAction.name} onError={onError} />
        ) : (
          <p className="text-xs leading-relaxed text-muted">
            Le plugin de cette touche n’est pas installé. Elle remarchera, avec ses réglages, dès qu’il le sera.
          </p>
        )}
        <button type="button" className="control flex items-center justify-center gap-2" onClick={test}>
          <Play size={14} /> Tester
        </button>
        {lastResult?.message && (
          <p role="status" className={`text-xs ${lastResult.outcome === 'ok' ? 'text-muted' : 'text-danger'}`}>
            {lastResult.message}
          </p>
        )}
      </section>

      <hr className="border-line" />

      <label className="flex flex-col gap-1.5">
        <span className="text-xs text-muted">Titre</span>
        <textarea
          rows={2}
          maxLength={120}
          disabled={!canSetTitle}
          placeholder={canSetTitle ? undefined : 'Géré par le plugin'}
          className="control h-auto resize-none py-1.5"
          value={title}
          onChange={(event) => {
            setTitle(event.target.value);
            update({ title: event.target.value });
          }}
        />
      </label>

      <fieldset className="flex min-w-0 flex-col gap-2">
        <legend className="mb-1.5 text-xs text-muted">Icône</legend>
        <div className="grid grid-cols-6 gap-1">
          {EMOJIS.map((value) => (
            <button
              key={value}
              type="button"
              aria-label={`Icône ${value}`}
              aria-pressed={emoji === value}
              className={`grid aspect-square place-items-center rounded-md text-lg hover:bg-raised ${emoji === value ? 'bg-raised ring-1 ring-accent' : ''}`}
              onClick={() => setIcon({ kind: 'emoji', value })}
            >
              {value}
            </button>
          ))}
        </div>
        <div className="flex gap-2">
          <input
            aria-label="Autre emoji"
            placeholder="Autre emoji"
            maxLength={16}
            className="control min-w-0 flex-1"
            value={emoji}
            onChange={(event) => {
              const value = event.target.value.trim();
              setIcon(value ? { kind: 'emoji', value } : { kind: 'default' });
            }}
          />
          <button type="button" className="control flex items-center gap-2" onClick={() => void pickImage()}>
            <ImagePlus size={15} /> Image
          </button>
        </div>
        {keyData.icon.kind !== 'default' && (
          <button type="button" className="self-start text-xs text-muted underline hover:text-ink" onClick={() => setIcon({ kind: 'default' })}>
            Revenir à l’icône d’origine
          </button>
        )}
      </fieldset>

      <label className="flex items-center justify-between">
        <span className="text-xs text-muted">Couleur de fond</span>
        <input
          type="color"
          className="h-8 w-14 rounded-md border border-line bg-raised p-1"
          value={keyData.background}
          onChange={(event) => update({ background: event.target.value })}
        />
      </label>

      <button
        type="button"
        className="control flex items-center justify-center gap-2 text-danger"
        onClick={() => dispatch({ type: 'key.delete', pageId, position })}
      >
        <Trash2 size={15} /> Supprimer la touche
      </button>
    </div>
  );
}
