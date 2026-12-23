import { FileDown, MonitorSmartphone, Pencil, Plus, Puzzle, Redo2, Settings, Trash2, Undo2 } from 'lucide-react';
import { useState } from 'react';
import type { DeckState } from '@shared/model';
import type { Preferences } from '@shared/protocol';
import { api, errorMessage, type Dispatch } from './api';
import { ConfirmDialog } from './confirm-dialog';
import { EditableName } from './editable-name';
import { ImportDialog } from './import-dialog';
import { LanDialog } from './lan-dialog';
import { PluginsDialog } from './plugins-dialog';
import { SettingsDialog } from './settings-dialog';

interface Props {
  state: DeckState;
  preferences: Preferences | null;
  /** Selected cell. */
  position: string | null;
  dispatch: Dispatch;
  onPreferences: (preferences: Preferences) => void;
  onError: (message: string) => void;
}

export function TopBar({ state, preferences, position, dispatch, onPreferences, onError }: Props) {
  const [mode, setMode] = useState<'idle' | 'creating' | 'renaming' | 'deleting' | 'lan' | 'plugins' | 'settings' | 'import'>('idle');
  const { profile, profiles } = state;
  const idle = () => setMode('idle');
  const isDeckOpen = preferences?.isDeckOpen ?? false;

  return (
    <header className="col-span-3 flex h-14 items-center gap-1 bg-panel px-3 shadow-[0_1px_0_rgb(35_38_42/0.14)]">
      {mode === 'creating' || mode === 'renaming' ? (
        <EditableName
          key={mode}
          value={mode === 'renaming' ? profile.name : ''}
          label="Nom du profil"
          onCancel={idle}
          onSubmit={(name) => {
            dispatch(
              mode === 'renaming'
                ? { type: 'profile.rename', profileId: profile.id, name }
                : { type: 'profile.create', name },
            );
            idle();
          }}
        />
      ) : (
        <select
          aria-label="Profil"
          className="control w-56 font-semibold"
          value={profile.id}
          onChange={(event) => dispatch({ type: 'profile.activate', profileId: event.target.value })}
        >
          {profiles.map(({ id, name }) => (
            <option key={id} value={id}>{name}</option>
          ))}
        </select>
      )}
      <button className="icon-button ml-1" aria-label="Nouveau profil" title="Nouveau profil" onClick={() => setMode('creating')}>
        <Plus size={18} />
      </button>
      <button className="icon-button" aria-label="Renommer le profil" title="Renommer le profil" onClick={() => setMode('renaming')}>
        <Pencil size={16} />
      </button>
      <button
        className="icon-button"
        aria-label="Supprimer le profil"
        title="Supprimer le profil"
        disabled={profiles.length < 2}
        onClick={() => setMode('deleting')}
      >
        <Trash2 size={16} />
      </button>

      <div className="mx-2 h-6 w-px bg-line" />
      <button className="icon-button" aria-label="Annuler la dernière modification" title="Annuler (Ctrl Z)" disabled={!state.canUndo} onClick={() => dispatch({ type: 'history.undo' })}>
        <Undo2 size={17} />
      </button>
      <button className="icon-button" aria-label="Rétablir" title="Rétablir (Ctrl Y)" disabled={!state.canRedo} onClick={() => dispatch({ type: 'history.redo' })}>
        <Redo2 size={17} />
      </button>

      <div className="ml-auto flex items-center gap-2">
        <button className="control flex items-center gap-2" onClick={() => setMode('import')}>
          <FileDown size={16} /> Importer
        </button>
        <button className="control flex items-center gap-2" onClick={() => setMode('plugins')}>
          <Puzzle size={16} /> Plugins
        </button>
        <button className="control flex items-center gap-2" onClick={() => setMode('settings')}>
          <Settings size={16} /> Réglages
        </button>
        <button
          className="control control-strong flex items-center gap-2"
          onClick={() => void api.setDeckOpen(!isDeckOpen).catch((reason: unknown) => onError(errorMessage(reason)))}
        >
          <MonitorSmartphone size={16} /> {isDeckOpen ? 'Masquer le deck' : 'Afficher le deck'}
        </button>
      </div>

      {mode === 'plugins' && <PluginsDialog onClose={idle} />}
      {mode === 'import' && <ImportDialog pageId={state.activePageId} position={position} onClose={idle} />}
      {mode === 'settings' && (
        <SettingsDialog
          preferences={preferences}
          onChange={onPreferences}
          onOpenLan={() => setMode('lan')}
          onClose={idle}
          onError={onError}
        />
      )}
      {mode === 'lan' && <LanDialog onClose={idle} onError={onError} />}
      {mode === 'deleting' && (
        <ConfirmDialog
          title={`Supprimer le profil « ${profile.name} » ?`}
          detail="Ses pages et ses touches seront supprimées définitivement."
          confirmLabel="Supprimer le profil"
          onConfirm={() => dispatch({ type: 'profile.delete', profileId: profile.id })}
          onClose={idle}
        />
      )}
    </header>
  );
}
