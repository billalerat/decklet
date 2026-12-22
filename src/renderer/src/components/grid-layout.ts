import type { CSSProperties } from 'react';
import type { Grid } from '@shared/model';

/**
 * Largest square keys that fit in the parent, which must have `container-type: size`.
 * Sizes are in pixels.
 */
export function gridLayout(grid: Grid, gap: number, padding = 0, maxKey = 10_000): CSSProperties {
  const fit = (total: string, count: number) =>
    `(${total} - ${2 * padding + (count - 1) * gap}px) / ${count}`;
  const key = `min(${maxKey}px, ${fit('100cqw', grid.columns)}, ${fit('100cqh', grid.rows)})`;
  return {
    display: 'grid',
    boxSizing: 'border-box',
    gap,
    padding,
    gridTemplateColumns: `repeat(${grid.columns}, ${key})`,
    gridAutoRows: key,
  };
}
