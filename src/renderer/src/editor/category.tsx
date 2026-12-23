import { ChevronRight } from 'lucide-react';
import type { ReactNode } from 'react';

interface Props {
  name: string;
  count: number;
  isOpen: boolean;
  onToggle: () => void;
  children: ReactNode;
}

/** A part of the list of actions, that opens and closes. */
export function Category({ name, count, isOpen, onToggle, children }: Props) {
  return (
    <section>
      <button
        type="button"
        aria-expanded={isOpen}
        className="flex min-h-10 w-full items-center gap-2 rounded-lg px-2 text-left font-semibold hover:bg-raised/70"
        onClick={onToggle}
      >
        <ChevronRight size={16} aria-hidden className={`shrink-0 text-muted transition-transform duration-100 motion-reduce:transition-none ${isOpen ? 'rotate-90' : ''}`} />
        <span className="min-w-0 flex-1 truncate">{name}</span>
        <span aria-hidden className="text-xs font-medium text-muted tabular-nums">{count}</span>
      </button>
      {isOpen && children}
    </section>
  );
}

export const categoriesOf = (actions: readonly { category: string }[]) => [...new Set(actions.map((action) => action.category))];
