import { useEffect, useRef } from 'react';
import type { DeckState, Key } from '@shared/model';

export type KeyCommand = 'copy' | 'cut' | 'paste' | 'pin' | 'delete';

interface Props {
  x: number;
  y: number;
  keyData: Key | undefined;
  state: DeckState;
  onCommand: (command: KeyCommand) => void;
  onClose: () => void;
}

/** Right click on a cell. */
export function KeyMenu({ x, y, keyData, state, onCommand, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector('button')?.focus();
    const close = (event: Event) => !ref.current?.contains(event.target as Node) && onClose();
    window.addEventListener('pointerdown', close, true);
    window.addEventListener('blur', onClose);
    return () => {
      window.removeEventListener('pointerdown', close, true);
      window.removeEventListener('blur', onClose);
    };
  }, [onClose]);

  const items: [KeyCommand, string, string, boolean][] = [
    ['copy', 'Copier', 'Ctrl C', !!keyData],
    ['cut', 'Couper', 'Ctrl X', !!keyData],
    ['paste', 'Coller', 'Ctrl V', state.canPaste],
    ['pin', keyData?.pinned ? 'Ne plus épingler' : 'Épingler sur toutes les pages', '', !!keyData && keyData.actionId !== 'decklet.nav.folder'],
    ['delete', 'Supprimer', 'Suppr', !!keyData],
  ];
  return (
    <div
      ref={ref}
      role="menu"
      className="fixed z-40 w-64 rounded-xl bg-raised p-1.5 shadow-[0_0_0_1px_rgb(35_38_42/0.14),0_12px_30px_rgb(35_38_42/0.35)]"
      style={{ left: Math.min(x, window.innerWidth - 268), top: Math.min(y, window.innerHeight - 220) }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          onClose();
        }
        if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
        event.preventDefault();
        const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
        const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
        buttons.at((index + (event.key === 'ArrowDown' ? 1 : -1)) % buttons.length)?.focus();
      }}
    >
      {items.map(([command, name, shortcut, isPossible]) => (
        <button
          key={command}
          type="button"
          role="menuitem"
          disabled={!isPossible}
          className={`flex h-9 w-full items-center justify-between rounded-lg px-3 text-left font-medium hover:bg-panel focus-visible:bg-panel focus-visible:outline-none disabled:opacity-40 ${command === 'delete' ? 'text-danger' : ''}`}
          onClick={() => {
            onCommand(command);
            onClose();
          }}
        >
          {name}
          <span className="text-xs text-muted">{shortcut}</span>
        </button>
      ))}
    </div>
  );
}
