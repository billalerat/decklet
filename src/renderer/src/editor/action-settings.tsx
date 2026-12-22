import { AppWindow, FolderOpen } from 'lucide-react';
import { useState } from 'react';
import { folderPage, type ActionSettings, type DeckState, type Key } from '@shared/model';
import { api, errorMessage, type Dispatch } from './api';
import { Choice, Field } from './form';
import { SoundSettings } from './sound-settings';
import { ShortcutInput, type Shortcut } from './shortcut-input';

interface Props {
  state: DeckState;
  pageId: string;
  position: string;
  keyData: Key;
  dispatch: Dispatch;
  onError: (message: string) => void;
}

/** The form of each built-in action. Setting names are those of `src-tauri/src/actions`. */
export function ActionSettingsForm({ state, pageId, position, keyData, dispatch, onError }: Props) {
  // Local draft: waiting for the round trip to the core would move the caret.
  const [draft, setDraft] = useState<ActionSettings>(keyData.settings);

  const set = (changes: ActionSettings) => {
    const settings = { ...draft, ...changes };
    setDraft(settings);
    dispatch({ type: 'key.update', pageId, position, patch: { settings } });
  };
  const text = (name: string, fallback = '') => {
    const value = draft[name];
    return typeof value === 'string' ? value : fallback;
  };
  const field = (name: string) => ({
    value: text(name),
    onChange: (event: { target: { value: string } }) => set({ [name]: event.target.value }),
  });

  const takeProgramIcon = async (path: string) => {
    try {
      dispatch({ type: 'key.update', pageId, position, patch: { icon: await api.getProgramIcon(path) } });
    } catch (reason) {
      onError(errorMessage(reason));
    }
  };

  const pickProgram = async () => {
    try {
      const path = await api.pickProgram();
      if (!path) return;
      set({ path });
      // A key without an icon of its own takes the one of its program.
      if (keyData.icon.kind === 'default') await takeProgramIcon(path);
    } catch (reason) {
      onError(errorMessage(reason));
    }
  };

  switch (keyData.actionId) {
    case 'decklet.system.run':
      return (
        <>
          <Choice
            label="Type de lancement"
            value={text('mode', 'app')}
            options={[['app', 'Application'], ['command', 'Commande']]}
            onChange={(mode) => set({ mode })}
          />
          {text('mode', 'app') === 'app' ? (
            <>
              <Field label="Programme ou fichier">
                <span className="flex gap-2">
                  <input className="control min-w-0 flex-1" spellCheck={false} placeholder="C:\…\obs64.exe" {...field('path')} />
                  <button type="button" className="icon-button" aria-label="Parcourir" title="Parcourir" onClick={() => void pickProgram()}>
                    <FolderOpen size={16} />
                  </button>
                </span>
              </Field>
              <Field label="Arguments (facultatif)">
                <input className="control" spellCheck={false} {...field('args')} />
              </Field>
              {text('path') && (
                <button type="button" className="control flex items-center justify-center gap-2" onClick={() => void takeProgramIcon(text('path'))}>
                  <AppWindow size={16} /> Prendre l’icône du programme
                </button>
              )}
            </>
          ) : (
            <Field label="Commande">
              <textarea rows={3} spellCheck={false} className="control h-auto resize-y py-1.5 font-mono text-xs" placeholder="shutdown /s /t 0" {...field('command')} />
            </Field>
          )}
        </>
      );

    case 'decklet.system.openUrl':
      return (
        <Field label="Adresse">
          <input className="control" spellCheck={false} inputMode="url" placeholder="https://exemple.fr" {...field('url')} />
        </Field>
      );

    case 'decklet.system.keys':
      return (
        <>
          <Choice
            label="Type de saisie"
            value={text('mode', 'shortcut')}
            options={[['shortcut', 'Raccourci'], ['text', 'Texte']]}
            onChange={(mode) => set({ mode })}
          />
          {text('mode', 'shortcut') === 'shortcut' ? (
            <ShortcutInput value={(draft['shortcut'] as Shortcut | null | undefined) ?? null} onChange={(shortcut) => set({ shortcut })} />
          ) : (
            <>
              <Field label="Texte à saisir">
                <textarea rows={4} maxLength={5000} className="control h-auto resize-y py-1.5" {...field('text')} />
              </Field>
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  className="size-4 accent-accent"
                  checked={draft['enter'] === true}
                  onChange={(event) => set({ enter: event.target.checked })}
                />
                Appuyer sur Entrée à la fin
              </label>
            </>
          )}
        </>
      );

    case 'decklet.system.http': {
      const method = text('method', 'GET');
      return (
        <>
          <Field label="Méthode">
            <select className="control" {...field('method')} value={method}>
              {['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].map((name) => <option key={name}>{name}</option>)}
            </select>
          </Field>
          <Field label="Adresse">
            <input className="control" spellCheck={false} inputMode="url" placeholder="http://192.168.1.10/api" {...field('url')} />
          </Field>
          <Field label="En-têtes (un par ligne)">
            <textarea rows={2} spellCheck={false} className="control h-auto resize-y py-1.5 font-mono text-xs" placeholder="Authorization: Bearer …" {...field('headers')} />
          </Field>
          {method !== 'GET' && (
            <Field label="Contenu">
              <textarea rows={4} spellCheck={false} className="control h-auto resize-y py-1.5 font-mono text-xs" placeholder='{"on": true}' {...field('body')} />
            </Field>
          )}
        </>
      );
    }

    case 'decklet.nav.page':
      return (
        <Field label="Page à afficher">
          <select className="control" {...field('target')} value={text('target', 'next')}>
            <option value="next">Page suivante</option>
            <option value="previous">Page précédente</option>
            {state.profile.pages.filter((page) => page.parentId === null).map(({ id, name }) => (
              <option key={id} value={id}>{name}</option>
            ))}
          </select>
        </Field>
      );

    case 'decklet.nav.profile':
      return (
        <Field label="Profil à afficher">
          <select className="control" {...field('profileId')}>
            <option value="">Choisir…</option>
            {state.profiles.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
          </select>
        </Field>
      );

    case 'decklet.nav.folder': {
      const folder = folderPage(state.profile.pages, keyData);
      if (!folder) return null;
      return (
        <>
          <Field label="Nom du dossier">
            <input
              className="control"
              maxLength={60}
              defaultValue={folder.name}
              onChange={(event) => {
                const name = event.target.value.trim();
                if (name) dispatch({ type: 'page.rename', pageId: folder.id, name });
              }}
            />
          </Field>
          <button type="button" className="control" onClick={() => dispatch({ type: 'page.activate', pageId: folder.id })}>
            Modifier le contenu
          </button>
        </>
      );
    }

    default:
      return <SoundSettings actionId={keyData.actionId} settings={draft} set={set} onError={onError} />;
  }
}
