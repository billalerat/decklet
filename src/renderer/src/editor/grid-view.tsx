import { useDraggable, useDroppable } from '@dnd-kit/core';
import { Plus } from 'lucide-react';
import type { CSSProperties } from 'react';
import { GRID_LIMITS, isInsideGrid, type DeckState, type Grid, type Key, type Page } from '@shared/model';
import type { Outcome } from '@shared/protocol';
import { DeckPanel, KeyGrid, Rail } from '../components/deck-panel';
import { KeyFace, useKeyLabel } from '../components/key-face';
import { editorImageUrl, type Dispatch } from './api';
import type { DragSource } from './editor';

interface Props {
  state: DeckState;
  page: Page;
  /** Size of the screen that shows the deck. */
  screen: { width: number; height: number };
  selected: string | null;
  /** "pageId/position" of the keys currently held on a deck. */
  pressed: ReadonlySet<string>;
  feedback: ReadonlyMap<string, Outcome>;
  dispatch: Dispatch;
  onSelect: (position: string | null) => void;
  onDelete: (position: string) => void;
  /** Right click on a cell. */
  onMenu: (position: string, x: number, y: number) => void;
}

const range = (min: number, max: number) => Array.from({ length: max - min + 1 }, (_, i) => min + i);
const COLUMNS = range(GRID_LIMITS.minColumns, GRID_LIMITS.maxColumns);
const ROWS = range(GRID_LIMITS.minRows, GRID_LIMITS.maxRows);
const nothing = () => undefined;

export function GridView({ state, page, screen, selected, pressed, feedback, dispatch, onSelect, onDelete, onMenu }: Props) {
  const { grid, pages } = state.profile;
  const hidden = Object.keys(page.keys).filter((position) => !isInsideGrid(position, grid)).length;
  const ratio = screen.width / screen.height;

  return (
    <div
      className="flex min-h-0 flex-1 flex-col items-center gap-4 px-8 pt-3 pb-6"
      onClick={(event) => event.target === event.currentTarget && onSelect(null)}
    >
      <GridSize grid={grid} dispatch={dispatch} />
      <div className="grid min-h-0 w-full flex-1 place-items-center [container-type:size]">
        <div
          data-testid="grid"
          className="overflow-hidden rounded-[5px] shadow-[0_0_0_10px_#0b0b0c,0_0_0_11px_#3a3c3f,0_22px_40px_rgb(35_38_42/0.4)]"
          style={{ width: `min(100cqw - 24px, (100cqh - 24px) * ${ratio}, 1100px)`, aspectRatio: ratio }}
        >
          <DeckPanel
            rail={
              <div inert aria-hidden className="contents">
                <Rail
                  pages={pages.filter(({ parentId }) => parentId === null)}
                  active={page}
                  hasProfiles={state.profiles.length > 1}
                  imageUrl={editorImageUrl}
                  onShowPage={nothing}
                  onShowProfiles={nothing}
                />
              </div>
            }
          >
            <div className="deck-page">
              <KeyGrid page={page} pages={pages} grid={grid}>
                {(position, keyData, style, size) => (
                  <Cell
                    key={position}
                    position={position}
                    keyData={keyData}
                    style={style}
                    size={size}
                    selected={position === selected}
                    pressed={pressed.has(`${page.id}/${position}`)}
                    outcome={feedback.get(keyData?.id ?? '')}
                    onSelect={() => onSelect(position)}
                    onDelete={() => onDelete(position)}
                    onMenu={(x, y) => onMenu(position, x, y)}
                  />
                )}
              </KeyGrid>
            </div>
          </DeckPanel>
        </div>
      </div>
      {hidden > 0 && (
        <p className="text-xs text-ink/80">
          {hidden === 1 ? '1 touche est masquée' : `${hidden} touches sont masquées`} hors de la grille. Agrandis la grille
          pour les retrouver.
        </p>
      )}
    </div>
  );
}

function GridSize({ grid, dispatch }: { grid: Grid; dispatch: Dispatch }) {
  return (
    <div className="flex items-center gap-2 text-ink/80">
      <span className="font-medium">Grille</span>
      <select
        aria-label="Colonnes"
        className="control"
        value={grid.columns}
        onChange={(event) => dispatch({ type: 'grid.resize', columns: Number(event.target.value) })}
      >
        {COLUMNS.map((n) => <option key={n}>{n}</option>)}
      </select>
      ×
      <select
        aria-label="Lignes"
        className="control"
        value={grid.rows}
        onChange={(event) => dispatch({ type: 'grid.resize', rows: Number(event.target.value) })}
      >
        {ROWS.map((n) => <option key={n}>{n}</option>)}
      </select>
    </div>
  );
}

interface CellProps {
  position: string;
  keyData: Key | undefined;
  style: CSSProperties;
  size: Grid;
  selected: boolean;
  pressed: boolean;
  outcome: Outcome | undefined;
  onSelect: () => void;
  onDelete: () => void;
  onMenu: (x: number, y: number) => void;
}

function Cell({ position, keyData, style, size, selected, pressed, outcome, onSelect, onDelete, onMenu }: CellProps) {
  const data: DragSource | undefined = keyData && { kind: 'key', position, keyData };
  const draggable = useDraggable({ id: `key:${position}`, disabled: !keyData, ...(data ? { data } : {}) });
  const droppable = useDroppable({ id: position });
  const keyLabel = useKeyLabel();
  const [column = 0, row = 0] = position.split(',').map(Number);
  const place = `colonne ${column + 1}, ligne ${row + 1}`;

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
      data-over={droppable.isOver}
      aria-pressed={selected}
      aria-label={keyData ? `${keyLabel(keyData)}, ${place}` : `Case vide, ${place}`}
      onClick={onSelect}
      onContextMenu={(event) => {
        event.preventDefault();
        onSelect();
        onMenu(event.clientX, event.clientY);
      }}
      onKeyUp={(event) => {
        if (keyData && (event.key === 'Delete' || event.key === 'Backspace')) onDelete();
      }}
      className="deck-cell"
      style={{ ...style, opacity: draggable.isDragging ? 0.3 : undefined }}
    >
      {keyData ? (
        <KeyFace keyData={keyData} size={size} imageUrl={editorImageUrl} isPressed={pressed} outcome={outcome} />
      ) : (
        <span className="slot size-full"><Plus className="slot-plus" /></span>
      )}
    </button>
  );
}
