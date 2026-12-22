import { useDraggable } from '@dnd-kit/core';
import { Search } from 'lucide-react';
import { useState } from 'react';
import { listActions, type ListedAction } from '@shared/actions';
import { ActionIcon } from '../components/action-icon';
import { usePresentation } from '../components/use-presentation';
import type { DragSource } from './editor';

interface Props {
  /** True when an empty cell is selected: a click then places the action there. */
  canPlace: boolean;
  onPlace: (actionId: string) => void;
}

/** "Écran" is found by "ecran". */
const simplify = (text: string) => text.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase();

export function ActionPalette({ canPlace, onPlace }: Props) {
  const [search, setSearch] = useState('');
  const { actions: pluginActions } = usePresentation();
  const words = simplify(search).split(/\s+/);
  const actions = listActions(pluginActions).filter((action) => {
    const text = simplify(`${action.name} ${action.category}`);
    return words.every((word) => text.includes(word));
  });
  const categories = [...new Set(actions.map((action) => action.category))];
  return (
    <aside aria-label="Actions" className="flex min-h-0 flex-col bg-panel">
      <label className="relative m-3 mb-1 block">
        <Search size={16} className="pointer-events-none absolute top-2.5 left-3 text-muted" />
        <input
          type="search"
          aria-label="Chercher une action"
          placeholder="Chercher une action"
          className="control w-full pl-9"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
      </label>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-3 pt-2">
        {categories.map((category) => (
          <section key={category}>
            <h2 className="field-label mb-1 px-2">{category}</h2>
            <ul>
              {actions.filter((action) => action.category === category).map((action) => (
                <li key={action.id}>
                  <PaletteItem action={action} onClick={() => canPlace && onPlace(action.id)} />
                </li>
              ))}
            </ul>
          </section>
        ))}
        {actions.length === 0 && <p className="px-2 text-muted">Aucune action ne correspond à « {search} ».</p>}
        <p className="mt-auto px-2 text-xs leading-relaxed text-muted">
          Glisse une action sur une case, ou sélectionne une case vide puis clique sur une action.
        </p>
      </div>
    </aside>
  );
}

function PaletteItem({ action, onClick }: { action: ListedAction; onClick: () => void }) {
  const data: DragSource = { kind: 'action', action };
  const { setNodeRef, listeners, attributes } = useDraggable({ id: `action:${action.id}`, data });
  return (
    <button
      ref={setNodeRef}
      {...attributes}
      {...listeners}
      type="button"
      onClick={onClick}
      title={action.tooltip}
      className="flex min-h-11 w-full items-center gap-3 rounded-lg px-2 text-left font-medium hover:bg-raised"
    >
      <ActionIcon action={action} className="size-8 rounded-md text-[17px]" />
      {action.name}
    </button>
  );
}
