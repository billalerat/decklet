import { ChevronDown } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import type { ListedAction } from '@shared/actions';
import { ActionIcon } from '../components/action-icon';
import { Category, categoriesOf } from './category';

interface Props {
  label: string;
  value: string;
  actions: readonly ListedAction[];
  /** Shown first, for "nothing". */
  empty?: string;
  /** Name of the current action when it is not in the list. */
  missing?: string;
  /** Drawn before the text while nothing is chosen. */
  icon?: ReactNode;
  onChange: (actionId: string) => void;
}

const ROW = 'flex min-h-9 w-full items-center gap-2.5 rounded-md px-2 text-left hover:bg-raised aria-selected:bg-raised aria-selected:font-semibold';

/** The chosen action. A click opens the categories below it, one at a time. */
export function ActionSelect({ label, value, actions, empty, missing, icon, onChange }: Props) {
  const current = actions.find((action) => action.id === value);
  const [isOpen, setIsOpen] = useState(false);
  const [category, setCategory] = useState<string | null>(null);
  const choose = (actionId: string) => {
    setIsOpen(false);
    if (actionId !== value) onChange(actionId);
  };

  return (
    <div
      className="flex flex-col gap-1.5"
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || !isOpen) return;
        event.preventDefault();
        setIsOpen(false);
      }}
    >
      <button
        type="button"
        aria-label={label}
        aria-expanded={isOpen}
        className="control flex w-full items-center gap-2.5 text-left"
        onClick={() => {
          setCategory(current?.category ?? null);
          setIsOpen(!isOpen);
        }}
      >
        {current ? <ActionIcon action={current} className="size-6 rounded text-[13px]" /> : icon}
        <span className="min-w-0 flex-1 truncate font-medium">{current?.name ?? (value ? (missing ?? 'Plugin absent') : empty)}</span>
        <ChevronDown size={16} aria-hidden className={`shrink-0 ${isOpen ? 'rotate-180' : ''}`} />
      </button>
      {isOpen && (
        <div role="listbox" aria-label={`Choix : ${label}`} className="rounded-lg bg-ground/45 p-1.5">
          {empty !== undefined && value && (
            <button type="button" role="option" aria-selected={false} className={ROW} onClick={() => choose('')}>{empty}</button>
          )}
          {categoriesOf(actions).map((name) => {
            const inside = actions.filter((action) => action.category === name);
            return (
              <Category key={name} name={name} count={inside.length} isOpen={category === name} onToggle={() => setCategory(category === name ? null : name)}>
                <div className="pb-1 pl-4">
                  {inside.map((action) => (
                    <button key={action.id} type="button" role="option" aria-selected={action.id === value} className={ROW} onClick={() => choose(action.id)}>
                      <ActionIcon action={action} className="size-6 rounded text-[13px]" />
                      <span className="min-w-0 truncate">{action.name}</span>
                    </button>
                  ))}
                </div>
              </Category>
            );
          })}
        </div>
      )}
    </div>
  );
}
