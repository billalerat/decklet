import { useState, type KeyboardEvent } from 'react';

/** Mirrors `Shortcut` in `src-tauri/src/actions/keys.rs`. */
export interface Shortcut {
  ctrl: boolean;
  shift: boolean;
  alt: boolean;
  meta: boolean;
  code: string;
  key: string;
}

const MODIFIERS = new Set(['Control', 'Shift', 'Alt', 'AltGraph', 'Meta']);

const NAMES: Record<string, string> = {
  Enter: 'Entrée', NumpadEnter: 'Entrée', Escape: 'Échap', Tab: 'Tab', Space: 'Espace', Backspace: 'Retour arrière',
  Delete: 'Suppr', Insert: 'Inser', Home: 'Début', End: 'Fin', PageUp: 'Page préc.', PageDown: 'Page suiv.',
  ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', PrintScreen: 'Impr. écran',
  MediaPlayPause: 'Lecture / pause', MediaTrackNext: 'Piste suivante', MediaTrackPrevious: 'Piste précédente',
  AudioVolumeUp: 'Volume +', AudioVolumeDown: 'Volume −', AudioVolumeMute: 'Muet',
};

/** Keys that many keyboards lack, or that the system keeps for itself. */
const SPECIAL_KEYS = [
  'MediaPlayPause', 'MediaTrackNext', 'MediaTrackPrevious', 'AudioVolumeUp', 'AudioVolumeDown', 'AudioVolumeMute',
  'PrintScreen', 'F13', 'F14', 'F15', 'F16', 'F17', 'F18', 'F19', 'F20',
];

export function describe(shortcut: Shortcut): string {
  const key = NAMES[shortcut.code] ?? (shortcut.key.length === 1 ? shortcut.key.toUpperCase() : shortcut.key);
  return [shortcut.ctrl && 'Ctrl', shortcut.alt && 'Alt', shortcut.shift && 'Maj', shortcut.meta && 'Win', key]
    .filter(Boolean)
    .join(' + ');
}

interface Props {
  value: Shortcut | null;
  onChange: (shortcut: Shortcut) => void;
}

export function ShortcutInput({ value, onChange }: Props) {
  const [recording, setRecording] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const onKeyDown = (event: KeyboardEvent) => {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();
    if (MODIFIERS.has(event.key)) return;
    setRecording(false);
    if (event.key === 'Dead' || event.key === 'Unidentified') {
      setProblem('Cette touche ne peut pas être enregistrée.');
      return;
    }
    const { ctrlKey: ctrl, shiftKey: shift, altKey: alt, metaKey: meta, code, key } = event;
    onChange({ ctrl, shift, alt, meta, code, key });
  };

  return (
    <div className="flex flex-col gap-2">
      <button
        type="button"
        aria-label="Raccourci"
        className={`control w-full ${recording ? 'border-accent text-accent' : ''}`}
        onClick={() => {
          if (recording) return;
          setProblem(null);
          setRecording(true);
        }}
        onBlur={() => setRecording(false)}
        onKeyDown={onKeyDown}
        // Releasing Enter or Space would otherwise click the button again.
        onKeyUp={(event) => event.preventDefault()}
      >
        {recording ? 'Appuie sur les touches…' : value ? describe(value) : 'Enregistrer un raccourci'}
      </button>
      <select
        aria-label="Touche spéciale"
        className="control w-full"
        value={value && SPECIAL_KEYS.includes(value.code) ? value.code : ''}
        onChange={(event) => {
          const code = event.target.value;
          if (code) onChange({ ctrl: false, shift: false, alt: false, meta: false, code, key: code });
        }}
      >
        <option value="">Touche spéciale…</option>
        {SPECIAL_KEYS.map((code) => <option key={code} value={code}>{NAMES[code] ?? code}</option>)}
      </select>
      {problem && <p className="text-xs text-danger">{problem}</p>}
    </div>
  );
}
