import { useDraggable } from '@dnd-kit/core';
import { listActions, type ListedAction } from '@shared/actions';
import { ActionIcon } from '../components/action-icon';
import { usePresentation } from '../components/use-presentation';
import type { DragSource } from './editor';

interface Props {
  /** True when an empty cell is selected: a click then places the action there. */
  canPlace: boolean;
  onPlace: (actionId: string) => void;
}

export function ActionPalette({ canPlace, onPlace }: Props) {
  const actions = listActions(usePresentation().actions);
  const categories = [...new Set(actions.map((action) => action.category))];
  return (
    <aside className="flex w-60 shrink-0 flex-col gap-5 overflow-y-auto border-r border-line bg-panel p-3">
      {categories.map((category) => (
        <section key={category}>
          <h2 className="mb-1.5 px-2 text-xs font-semibold text-muted">{category}</h2>
          <ul>
            {actions.filter((action) => action.category === category).map((action) => (
              <li key={action.id}>
                <PaletteItem action={action} onClick={() => canPlace && onPlace(action.id)} />
              </li>
            ))}
          </ul>
        </section>
      ))}
      <p className="mt-auto px-2 text-xs leading-relaxed text-muted">
        Glisse une action sur une case, ou sélectionne une case vide puis clique sur une action.
      </p>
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
      className="flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left hover:bg-raised"
    >
      <ActionIcon action={action} className="size-8 rounded-md text-base" />
      {action.name}
    </button>
  );
}
