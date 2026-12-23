import { FolderOpen, Power, Smartphone } from 'lucide-react';
import { useEffect, useRef, type ReactNode } from 'react';
import type { PreferenceChange, Preferences, Screen } from '@shared/protocol';
import { api, errorMessage } from './api';

interface Props {
  preferences: Preferences | null;
  onChange: (preferences: Preferences) => void;
  onOpenLan: () => void;
  onClose: () => void;
  onError: (message: string) => void;
}

const describe = (screen: Screen) => {
  const details = [`${screen.width} × ${screen.height}`];
  if (screen.isTouch) details.push('tactile');
  if (screen.isPrimary) details.push('principal');
  return `${screen.name} (${details.join(', ')})`;
};

export function SettingsDialog({ preferences, onChange, onOpenLan, onClose, onError }: Props) {
  const ref = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  const change = (value: PreferenceChange) =>
    api.changePreference(value).then(onChange, (reason: unknown) => {
      onError(errorMessage(reason));
      return api.getPreferences().then(onChange);
    });
  /** The box answers at once, and goes back if the app refuses. */
  const toggle = (type: 'keepRunning' | 'startsWithWindows' | 'autoProfile' | 'showsFrames') => (value: boolean) => {
    if (preferences) onChange({ ...preferences, [type]: value });
    void change({ type, value });
  };

  const chosen = preferences?.deckScreen;
  // The same screen on another socket has another id: the core knows, the list only compares names.
  const current = preferences?.screens.find(({ id }) => id === chosen?.id) ?? preferences?.screens.find(({ name }) => name === chosen?.name);

  return (
    <dialog
      ref={ref}
      aria-label="Réglages"
      onCancel={onClose}
      className="m-auto w-[30rem] rounded-xl border border-line bg-panel p-5 text-ink shadow-2xl backdrop:bg-black/60"
    >
      <h2 className="text-base font-semibold">Réglages</h2>

      <label className="mt-4 flex flex-col gap-1.5">
        <span className="field-label">Écran du deck</span>
        <select
          className="control"
          disabled={!preferences}
          value={chosen ? (current?.id ?? chosen.id) : ''}
          onChange={(event) => void change({ type: 'deckScreen', value: event.target.value || null })}
        >
          <option value="">Dans une fenêtre</option>
          {chosen && !current && <option value={chosen.id}>{chosen.name} (débranché)</option>}
          {preferences?.screens.map((screen) => <option key={screen.id} value={screen.id}>{describe(screen)}</option>)}
        </select>
      </label>
      <p className="mt-2 text-xs leading-relaxed text-muted">
        Sur un écran, le deck prend toute la place. S’il est affiché quand Decklet se ferme, il revient au prochain démarrage.
      </p>
      <button className="control mt-3" onClick={() => void api.setDeckOpen(!preferences?.isDeckOpen).catch((reason: unknown) => onError(errorMessage(reason)))}>
        {preferences?.isDeckOpen ? 'Masquer le deck' : 'Afficher le deck'}
      </button>

      <hr className="my-5 border-line" />

      <div className="flex flex-col gap-4">
        <Toggle
          label="Garder Decklet près de l’horloge"
          detail="Fermer cette fenêtre laisse le deck en marche. Pour tout arrêter : clic droit sur l’icône, puis Quitter."
          checked={preferences?.keepRunning ?? false}
          disabled={!preferences}
          onChange={toggle('keepRunning')}
        />
        <Toggle
          label="Changer de profil selon l’application"
          detail="Chaque profil dit avec quels jeux ou applications il s’affiche. Pour le régler, ne sélectionne aucune touche."
          checked={preferences?.autoProfile ?? false}
          disabled={!preferences}
          onChange={toggle('autoProfile')}
        />
        <Toggle
          label="Images par seconde sous l’heure"
          detail="FPS et « 1 % low » du jeu au premier plan, sur toutes les pages. Windows peut demander ton accord la première fois."
          checked={preferences?.showsFrames ?? false}
          disabled={!preferences}
          onChange={toggle('showsFrames')}
        />
        {preferences?.startsWithWindows !== null && (
          <Toggle
            label="Lancer Decklet avec Windows"
            detail="Seul le deck s’affiche, sans cette fenêtre."
            checked={preferences?.startsWithWindows ?? false}
            disabled={!preferences}
            onChange={toggle('startsWithWindows')}
          />
        )}
      </div>

      <hr className="my-5 border-line" />

      <div className="flex flex-wrap gap-2">
        <button className="control flex items-center gap-2" onClick={() => void api.openConfigFolder()}>
          <FolderOpen size={15} /> Dossier de configuration
        </button>
        <button className="control flex items-center gap-2" onClick={onOpenLan}>
          <Smartphone size={15} /> Téléphone ou tablette
        </button>
        <button className="control flex items-center gap-2 text-danger" onClick={() => void api.quit()}>
          <Power size={15} /> Quitter Decklet
        </button>
        <button className="control ml-auto" onClick={onClose}>Fermer</button>
      </div>
    </dialog>
  );
}

interface ToggleProps {
  label: string;
  detail: ReactNode;
  checked: boolean;
  disabled: boolean;
  onChange: (value: boolean) => void;
}

function Toggle({ label, detail, checked, disabled, onChange }: ToggleProps) {
  return (
    <label className="flex cursor-pointer items-start gap-3">
      <input
        type="checkbox"
        className="mt-0.5 size-4 accent-accent"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span>
        {label}
        <span className="mt-1 block text-xs leading-relaxed text-muted">{detail}</span>
      </span>
    </label>
  );
}
