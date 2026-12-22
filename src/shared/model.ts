import { FOLDER_ACTION } from './actions';

/** Mirrors `src-tauri/src/model.rs`, which validates everything it receives. */

export const GRID_LIMITS = { minColumns: 1, maxColumns: 12, minRows: 1, maxRows: 8 } as const;

export interface Grid {
  columns: number;
  rows: number;
}

/** "column,row", zero-based. Same coordinates as the Stream Deck SDK. */
export type Position = string;

/** A tile fills the key, a cut-out is laid on it, and an ink drawing takes the colour of the text. */
export type ImageStyle = 'tile' | 'cutout' | 'ink';

export type ImageIcon = { kind: 'image'; file: string; style: ImageStyle };

export type Icon = { kind: 'default' } | { kind: 'emoji'; value: string } | ImageIcon;

export type ActionSettings = Record<string, unknown>;

export interface Key {
  id: string;
  actionId: string;
  title: string;
  icon: Icon;
  background: string;
  /** Left out for a key of one cell. */
  size?: Grid;
  settings: ActionSettings;
  /** Current state of a plugin action that has several. */
  state: number;
}

export interface Page {
  id: string;
  name: string;
  /** Set for folders: the page that holds the folder key. */
  parentId: string | null;
  /** Shown on the deck in place of the number of the page. */
  icon?: Icon;
  keys: Record<Position, Key>;
}

export interface Profile {
  id: string;
  name: string;
  grid: Grid;
  pages: Page[];
}

export interface DeckState {
  profiles: { id: string; name: string }[];
  profile: Profile;
  activePageId: string;
}

export interface KeyPatch {
  title?: string;
  icon?: Icon;
  background?: string;
  settings?: ActionSettings;
}

export type Command =
  | { type: 'profile.create'; name: string }
  | { type: 'profile.rename'; profileId: string; name: string }
  | { type: 'profile.delete'; profileId: string }
  | { type: 'profile.activate'; profileId: string }
  | { type: 'grid.resize'; columns?: number; rows?: number }
  | { type: 'page.create' }
  | { type: 'page.rename'; pageId: string; name: string }
  | { type: 'page.setIcon'; pageId: string; icon: Icon | null }
  | { type: 'page.delete'; pageId: string }
  | { type: 'page.activate'; pageId: string }
  | { type: 'key.assign'; pageId: string; position: Position; actionId: string }
  | { type: 'key.move'; pageId: string; from: Position; to: Position }
  | { type: 'key.resize'; pageId: string; position: Position; columns: number; rows: number }
  | { type: 'key.update'; pageId: string; position: Position; patch: KeyPatch }
  | { type: 'key.delete'; pageId: string; position: Position };

export function toPosition(column: number, row: number): Position {
  return `${column},${row}`;
}

export function isInsideGrid(position: Position, grid: Grid): boolean {
  const [column = -1, row = -1] = position.split(',').map(Number);
  return column >= 0 && row >= 0 && column < grid.columns && row < grid.rows;
}

/** The cells a key covers on this grid. A smaller grid cuts what goes over its edge. */
export function keySize(key: Key, position: Position, grid: Grid): Grid {
  const [column = 0, row = 0] = position.split(',').map(Number);
  const { columns, rows } = key.size ?? { columns: 1, rows: 1 };
  return { columns: Math.min(columns, grid.columns - column), rows: Math.min(rows, grid.rows - row) };
}

/** What to draw, in reading order: each key once, then the cells that are free. */
export function layout(page: Page, grid: Grid): { position: Position; key: Key | undefined; size: Grid }[] {
  const covered = new Set<Position>();
  for (const [position, key] of Object.entries(page.keys)) {
    if (!isInsideGrid(position, grid)) continue;
    const [column = 0, row = 0] = position.split(',').map(Number);
    const size = keySize(key, position, grid);
    for (let x = 0; x < size.columns; x++) {
      for (let y = 0; y < size.rows; y++) if (x || y) covered.add(toPosition(column + x, row + y));
    }
  }
  return Array.from({ length: grid.rows * grid.columns }, (_, i) => toPosition(i % grid.columns, Math.floor(i / grid.columns)))
    .filter((position) => !covered.has(position))
    .map((position) => {
      const key = page.keys[position];
      return { position, key, size: key ? keySize(key, position, grid) : { columns: 1, rows: 1 } };
    });
}

export function activePage(state: DeckState): Page {
  const page = state.profile.pages.find((p) => p.id === state.activePageId) ?? state.profile.pages[0];
  if (!page) throw new Error('A profile always has at least one page');
  return page;
}

/** From the root page down to the given one. */
export function pagePath(pages: Page[], page: Page): Page[] {
  const path = [page];
  let parent = pages.find((p) => p.id === page.parentId);
  while (parent && !path.includes(parent)) {
    path.unshift(parent);
    parent = pages.find((p) => p.id === path[0]?.parentId);
  }
  return path;
}

/** The page behind a folder key. */
export function folderPage(pages: Page[], key: Key | undefined): Page | undefined {
  return key?.actionId === FOLDER_ACTION ? pages.find((page) => page.id === key.settings['pageId']) : undefined;
}
