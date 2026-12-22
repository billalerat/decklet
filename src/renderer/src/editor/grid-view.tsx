import { useDraggable, useDroppable } from '@dnd-kit/core';
import { isInsideGrid, toPosition, type Grid, type Key, type Page } from '@shared/model';
import type { Outcome } from '@shared/protocol';
import { gridLayout } from '../components/grid-layout';
import { KeyFace, useKeyLabel } from '../components/key-face';
import { editorImageUrl } from './api';
import type { DragSource } from './editor';

interface Props {
  grid: Grid;
  page: Page;
  selected: string | null;
  /** "pageId/position" of the keys currently held on a deck. */
  pressed: ReadonlySet<string>;
  feedback: ReadonlyMap<string, Outcome>;
  onSelect: (position: string | null) => void;
  onDelete: (position: string) => void;
}

export function GridView({ grid, page, selected, pressed, feedback, onSelect, onDelete }: Props) {
  const positions = Array.from({ length: grid.rows * grid.columns }, (_, i) =>
    toPosition(i % grid.columns, Math.floor(i / grid.columns)),
  );
  const hidden = Object.keys(page.keys).filter((position) => !isInsideGrid(position, grid)).length;

  return (
    <div
      className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 p-8"
      onClick={(event) => event.target === event.currentTarget && onSelect(null)}
    >
      <div className="grid min-h-0 w-full flex-1 place-items-center [container-type:size]">
        <div
          data-testid="grid"
          className="rounded-2xl bg-[#0a0b0c] ring-1 ring-line"
          style={gridLayout(grid, 10, 16, 112)}
        >
          {positions.map((position) => (
            <Cell
              key={position}
              position={position}
              keyData={page.keys[position]}
              selected={position === selected}
              pressed={pressed.has(`${page.id}/${position}`)}
              outcome={feedback.get(page.keys[position]?.id ?? '')}
              onSelect={() => onSelect(position)}
              onDelete={() => onDelete(position)}
            />
          ))}
        </div>
      </div>
      {hidden > 0 && (
        <p className="text-xs text-muted">
          {hidden === 1 ? '1 touche est masquée' : `${hidden} touches sont masquées`} hors de la grille. Agrandis la grille
          pour les retrouver.
        </p>
      )}
    </div>
  );
}

interface CellProps {
  position: string;
  keyData: Key | undefined;
  selected: boolean;
  pressed: boolean;
  outcome: Outcome | undefined;
  onSelect: () => void;
  onDelete: () => void;
}

function Cell({ position, keyData, selected, pressed, outcome, onSelect, onDelete }: CellProps) {
  const data: DragSource | undefined = keyData && { kind: 'key', position, keyData };
  const draggable = useDraggable({ id: `key:${position}`, disabled: !keyData, ...(data ? { data } : {}) });
  const droppable = useDroppable({ id: position });
  const keyLabel = useKeyLabel();
  const [column = 0, row = 0] = position.split(',').map(Number);
  const place = `colonne ${column + 1}, ligne ${row + 1}`;

  const ring = droppable.isOver || selected ? 'ring-2 ring-accent' : pressed ? 'ring-2 ring-white' : '';
  return (
    <button
      type="button"
      ref={(node) => {
        draggable.setNodeRef(node);
        droppable.setNodeRef(node);
      }}
      {...(keyData ? draggable.listeners : {})}
      data-position={position}
      data-pressed={pressed}
      aria-pressed={selected}
      aria-label={keyData ? `${keyLabel(keyData)}, ${place}` : `Case vide, ${place}`}
      onClick={onSelect}
      onKeyUp={(event) => {
        if (keyData && (event.key === 'Delete' || event.key === 'Backspace')) onDelete();
      }}
      className={`min-w-0 rounded-[14%] ring-offset-2 ring-offset-[#0a0b0c] ${ring} ${
        keyData ? '' : 'border border-line bg-panel hover:bg-raised'
      } ${draggable.isDragging ? 'opacity-30' : ''}`}
    >
      {keyData && <KeyFace keyData={keyData} imageUrl={editorImageUrl} outcome={outcome} />}
    </button>
  );
}
