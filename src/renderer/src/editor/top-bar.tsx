import { MonitorSmartphone, Pencil, Plus, Puzzle, Settings, Trash2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { GRID_LIMITS, type DeckState } from '@shared/model';
import { api, errorMessage, type Dispatch } from './api';
import { ConfirmDialog } from './confirm-dialog';
import { EditableName } from './editable-name';
import { LanDialog } from './lan-dialog';
import { PluginsDialog } from './plugins-dialog';
import { SettingsDialog } from './settings-dialog';

interface Props {
  state: DeckState;
  dispatch: Dispatch;
  onError: (message: string) => void;
}

const range = (min: number, max: number) => Array.from({ length: max - min + 1 }, (_, i) => min + i);
const COLUMNS = range(GRID_LIMITS.minColumns, GRID_LIMITS.maxColumns);
const ROWS = range(GRID_LIMITS.minRows, GRID_LIMITS.maxRows);

export function TopBar({ state, dispatch, onError }: Props) {
  const [mode, setMode] = useState<'idle' | 'creating' | 'renaming' | 'deleting' | 'lan' | 'plugins' | 'settings'>('idle');
  const [isDeckOpen, setIsDeckOpen] = useState(false);
  const { profile, profiles } = state;
  const idle = () => setMode('idle');

  useEffect(() => {
    void api.getPreferences().then((preferences) => setIsDeckOpen(preferences.isDeckOpen));
    return api.onDeckOpen(setIsDeckOpen);
  }, []);

  return (
    <header className="flex items-center gap-1 border-b border-line bg-panel px-3 py-2">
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
          className="control w-40"
          value={profile.id}
          onChange={(event) => dispatch({ type: 'profile.activate', profileId: event.target.value })}
        >
          {profiles.map(({ id, name }) => (
            <option key={id} value={id}>{name}</option>
          ))}
        </select>
      )}
      <button className="icon-button" aria-label="Nouveau profil" title="Nouveau profil" onClick={() => setMode('creating')}>
        <Plus size={16} />
      </button>
      <button className="icon-button" aria-label="Renommer le profil" title="Renommer le profil" onClick={() => setMode('renaming')}>
        <Pencil size={15} />
      </button>
      <button
        className="icon-button"
        aria-label="Supprimer le profil"
        title="Supprimer le profil"
        disabled={profiles.length < 2}
        onClick={() => setMode('deleting')}
      >
        <Trash2 size={15} />
      </button>

      <div className="mx-3 h-5 w-px bg-line" />

      <span className="text-muted">Grille</span>
      <select
        aria-label="Colonnes"
        className="control ml-1"
        value={profile.grid.columns}
        onChange={(event) => dispatch({ type: 'grid.resize', columns: Number(event.target.value) })}
      >
        {COLUMNS.map((n) => <option key={n}>{n}</option>)}
      </select>
      <span className="text-muted">×</span>
      <select
        aria-label="Lignes"
        className="control"
        value={profile.grid.rows}
        onChange={(event) => dispatch({ type: 'grid.resize', rows: Number(event.target.value) })}
      >
        {ROWS.map((n) => <option key={n}>{n}</option>)}
      </select>

      <div className="ml-auto flex items-center gap-1">
        <button className="control flex items-center gap-2" onClick={() => setMode('plugins')}>
          <Puzzle size={15} /> Plugins
        </button>
        <button className="control flex items-center gap-2" onClick={() => setMode('settings')}>
          <Settings size={15} /> Réglages
        </button>
        <button
          className="control flex items-center gap-2"
          aria-pressed={isDeckOpen}
          onClick={() => void api.setDeckOpen(!isDeckOpen).catch((reason: unknown) => onError(errorMessage(reason)))}
        >
          <MonitorSmartphone size={15} /> {isDeckOpen ? 'Masquer le deck' : 'Afficher le deck'}
        </button>
      </div>

      {mode === 'plugins' && <PluginsDialog onClose={idle} />}
      {mode === 'settings' && (
        <SettingsDialog isDeckOpen={isDeckOpen} onOpenLan={() => setMode('lan')} onClose={idle} onError={onError} />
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
