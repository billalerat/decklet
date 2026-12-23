import { Play, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { BUILTIN_ACTIONS, FOLDER_ACTION, MIXER_ACTION, PLAYER_ACTION, isBuiltin, listActions } from '@shared/actions';
import { activePage, visibleKeys, type DeckState, type Gesture, type Key, type KeyPatch } from '@shared/model';
import type { DiscordState, Outcome } from '@shared/protocol';
import { usePresentation } from '../components/use-presentation';
import { ActionSelect } from './action-select';
import { ActionForm } from './action-settings';
import { Choice } from './form';
import { GestureForm } from './gesture-form';
import { PluginSettings } from './plugin-settings';
import { api, type Dispatch } from './api';
import { ColorPicker } from './color-picker';
import { IconPicker } from './icon-picker';
import { PageForm } from './page-form';
import { SizePicker } from './size-picker';

interface Props {
  state: DeckState;
  discord: DiscordState | null;
  pageId: string;
  position: string | null;
  keyData: Key | undefined;
  lastResult: { outcome: Outcome; message: string } | null;
  /** Profiles follow the programs. */
  isAutomatic: boolean;
  dispatch: Dispatch;
  onError: (message: string) => void;
}

export function Inspector(props: Props) {
  return (
    <aside aria-label="Réglages de la touche ou de la page" className="min-h-0 overflow-y-auto bg-panel p-4">
      {props.keyData && props.position ? (
        <KeyForm {...props} position={props.position} keyData={props.keyData} />
      ) : props.position ? (
        <p className="mt-10 text-center leading-relaxed text-muted">Case vide. Choisis une action à gauche.</p>
      ) : (
        <PageForm key={props.pageId} state={props.state} page={activePage(props.state)} isAutomatic={props.isAutomatic} dispatch={props.dispatch} onError={props.onError} />
      )}
    </aside>
  );
}

function KeyForm({ state, discord, lastResult, pageId, position, keyData, dispatch, onError }: Props & { position: string; keyData: Key }) {
  // Local drafts: waiting for the round trip to the core would move the caret.
  const [title, setTitle] = useState(keyData.title);
  const [gesture, setGesture] = useState<Gesture | 'press'>('press');
  /** Colour of the logo chosen last. */
  const [brand, setBrand] = useState<string | null>(null);

  const { actions: pluginActions } = usePresentation();
  const actions = listActions(pluginActions);
  const pluginAction = pluginActions.find((action) => action.id === keyData.actionId);
  const canSetTitle = pluginAction?.userTitleEnabled ?? true;
  const defaultLabel = BUILTIN_ACTIONS.find((action) => action.id === keyData.actionId)?.label;

  /** Pages that keep their own key in this place. */
  const hiddenOn = keyData.pinned ? state.profile.pages.filter((page) => visibleKeys(page, state.profile.pages)[position]?.id !== keyData.id) : [];

  const update = (patch: KeyPatch) =>
    dispatch({ type: 'key.update', pageId, position, patch });

  // The outcome comes back as an event, like for any other press.
  const test = () => void api.testKey(pageId, position).catch(() => undefined);

  return (
    <div className="flex flex-col gap-5">
      {keyData.actionId !== MIXER_ACTION && (
        <Choice
          label="Geste"
          value={gesture}
          options={[['press', 'Appui'], ['double', keyData.double ? 'Double appui •' : 'Double appui'], ['long', keyData.long ? 'Appui long •' : 'Appui long']]}
          onChange={(value) => setGesture(value as Gesture | 'press')}
        />
      )}
      {gesture !== 'press' ? (
        <section aria-label="Réglages du geste" className="flex flex-col gap-3">
          <GestureForm key={gesture} {...{ pageId, position, keyData, gesture, state, discord, dispatch, onError }} />
        </section>
      ) : (
      <>
      <div className="flex flex-col gap-1.5">
        <span className="field-label">Action</span>
        <ActionSelect
          label="Action"
          value={keyData.actionId}
          actions={actions}
          {...(pluginAction ? { missing: pluginAction.name } : {})}
          onChange={(actionId) => dispatch({ type: 'key.assign', pageId, position, actionId })}
        />
      </div>

      <section aria-label="Réglages de l’action" className="flex flex-col gap-3">
        {isBuiltin(keyData.actionId) ? (
          <ActionForm
            {...{ state, discord, dispatch, onError }}
            actionId={keyData.actionId}
            settings={keyData.settings}
            onChange={(settings) => update({ settings })}
            onIcon={(icon, isOnlyDefault) => (!isOnlyDefault || keyData.icon.kind === 'default') && update({ icon })}
          />
        ) : pluginAction ? (
          pluginAction.hasInspector && <PluginSettings keyId={keyData.id} name={pluginAction.name} onError={onError} />
        ) : (
          <p className="text-xs leading-relaxed text-muted">
            Le plugin de cette touche n’est pas installé. Elle remarchera, avec ses réglages, dès qu’il le sera.
          </p>
        )}
        {keyData.actionId !== MIXER_ACTION && (
          <button type="button" className="control flex items-center justify-center gap-2" onClick={test}>
            <Play size={14} /> Tester
          </button>
        )}
        {lastResult?.message && (
          <p role="status" className={`text-xs ${lastResult.outcome === 'ok' ? 'text-muted' : 'text-danger'}`}>
            {lastResult.message}
          </p>
        )}
      </section>
      </>
      )}

      <hr className="border-line" />

      {/* These two draw everything themselves. */}
      {keyData.actionId !== MIXER_ACTION && keyData.actionId !== PLAYER_ACTION && (
        <>
          <label className="flex flex-col gap-1.5">
            <span className="field-label">Titre</span>
            <textarea
              rows={2}
              maxLength={120}
              disabled={!canSetTitle}
              placeholder={canSetTitle ? defaultLabel : 'Géré par le plugin'}
              className="control h-auto resize-none py-1.5"
              value={title}
              onChange={(event) => {
                setTitle(event.target.value);
                update({ title: event.target.value });
              }}
            />
          </label>

          <IconPicker
            icon={keyData.icon}
            onChange={(icon, color = null) => {
              setBrand(color);
              update({ icon });
            }}
            onError={onError}
          />

          <ColorPicker value={keyData.background} brand={brand} onChange={(background) => update({ background })} />
        </>
      )}
      <SizePicker
        grid={state.profile.grid}
        size={keyData.size ?? { columns: 1, rows: 1 }}
        onChange={(size) => dispatch({ type: 'key.resize', pageId, position, ...size })}
      />

      {keyData.actionId !== FOLDER_ACTION && state.profile.pages.length > 1 && (
        <label className="flex items-start gap-3">
          <input
            type="checkbox"
            className="mt-0.5 size-4 accent-accent"
            checked={keyData.pinned ?? false}
            onChange={(event) => dispatch({ type: 'key.pin', pageId, position, pinned: event.target.checked })}
          />
          <span>
            Afficher sur toutes les pages
            {hiddenOn.length > 0 && (
              <span className="mt-1 block text-xs leading-relaxed text-muted">
                Sa place est déjà prise sur : {hiddenOn.map(({ name }) => name).join(', ')}.
              </span>
            )}
          </span>
        </label>
      )}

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
