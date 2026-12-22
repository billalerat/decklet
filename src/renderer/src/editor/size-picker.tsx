import { useState } from 'react';
import type { Grid } from '@shared/model';

const MAX: Grid = { columns: 5, rows: 3 };

interface Props {
  grid: Grid;
  size: Grid;
  onChange: (size: Grid) => void;
}

/** Choose how many cells a key covers, by pointing at the last one. */
export function SizePicker({ grid, size, onChange }: Props) {
  const [aimed, setAimed] = useState<Grid | null>(null);
  const columns = Math.min(MAX.columns, grid.columns);
  const rows = Math.min(MAX.rows, grid.rows);
  const shown = aimed ?? size;
  return (
    <fieldset className="min-w-0" onMouseLeave={() => setAimed(null)}>
      <legend className="field-label mb-2">
        Taille : <span className="tabular-nums">{shown.columns} × {shown.rows}</span>
      </legend>
      <div className="inline-grid gap-1" style={{ gridTemplateColumns: `repeat(${columns}, 1.75rem)` }}>
        {Array.from({ length: columns * rows }, (_, i) => {
          const cell = { columns: (i % columns) + 1, rows: Math.floor(i / columns) + 1 };
          const isInside = cell.columns <= shown.columns && cell.rows <= shown.rows;
          return (
            <button
              key={i}
              type="button"
              aria-label={`${cell.columns} sur ${cell.rows}`}
              aria-pressed={cell.columns === size.columns && cell.rows === size.rows}
              className={`h-6 rounded-[5px] ${isInside ? 'bg-ink shadow-[inset_0_1px_0_rgb(255_255_255/0.2)]' : 'bg-ground/70 shadow-[inset_0_1px_2px_rgb(35_38_42/0.25)]'}`}
              onMouseEnter={() => setAimed(cell)}
              onClick={() => onChange(cell)}
            />
          );
        })}
      </div>
    </fieldset>
  );
}
