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

/** An action without a key of its own. */
export interface KeyAction {
  actionId: string;
  settings: ActionSettings;
}

export type Gesture = 'double' | 'long';

/** A program that brings up a profile. */
export interface AppRule {
  /** File name, such as "RainbowSix.exe". */
  app: string;
  name: string;
  /** True as long as it is open, false only while it is in front. */
  whileOpen: boolean;
  /** The page to show with it. Absent: the last one seen. */
  pageId?: string;
}

export interface Key {
  id: string;
  actionId: string;
  title: string;
  icon: Icon;
  background: string;
  /** Left out for a key of one cell. */
  size?: Grid;
  settings: ActionSettings;
  /** Done by a second press right after the first, and by a press that lasts. */
  double?: KeyAction;
  long?: KeyAction;
  /** Shown on every page where its place is free. */
  pinned?: boolean;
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
  /** For a folder: closes by itself this many seconds after a press. */
  autoBack?: number;
  keys: Record<Position, Key>;
}

export interface Profile {
  id: string;
  name: string;
  grid: Grid;
  apps?: AppRule[];
  pages: Page[];
}

export interface DeckState {
  profiles: { id: string; name: string }[];
  profile: Profile;
  activePageId: string;
  /** Changes with each undo or redo: the forms must forget what they had. */
  revision: number;
  canUndo: boolean;
  canRedo: boolean;
  canPaste: boolean;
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
  | { type: 'profile.setApps'; apps: AppRule[] }
  | { type: 'history.undo' | 'history.redo' }
  | { type: 'grid.resize'; columns?: number; rows?: number }
  | { type: 'page.create' }
  | { type: 'page.rename'; pageId: string; name: string }
  | { type: 'page.setIcon'; pageId: string; icon: Icon | null }
  | { type: 'page.setAutoBack'; pageId: string; seconds: number | null }
  | { type: 'page.delete'; pageId: string }
  | { type: 'page.activate'; pageId: string }
  | { type: 'key.assign'; pageId: string; position: Position; actionId: string }
  | { type: 'key.move'; pageId: string; from: Position; to: Position }
  | { type: 'key.resize'; pageId: string; position: Position; columns: number; rows: number }
  | { type: 'key.update'; pageId: string; position: Position; patch: KeyPatch }
  | { type: 'key.setGesture'; pageId: string; position: Position; gesture: Gesture; action: KeyAction | null }
  | { type: 'key.pin'; pageId: string; position: Position; pinned: boolean }
  | { type: 'key.delete' | 'key.copy' | 'key.paste'; pageId: string; position: Position };

export function toPosition(column: number, row: number): Position {
  return `${column},${row}`;
}

export function isInsideGrid(position: Position, grid: Grid): boolean {
  const [column = -1, row = -1] = position.split(',').map(Number);
  return column >= 0 && row >= 0 && column < grid.columns && row < grid.rows;
}

const ONE_CELL: Grid = { columns: 1, rows: 1 };

/** The cells a key covers on this grid. A smaller grid cuts what goes over its edge. */
export function keySize(key: Key, position: Position, grid: Grid): Grid {
  const [column = 0, row = 0] = position.split(',').map(Number);
  const { columns, rows } = key.size ?? ONE_CELL;
  return { columns: Math.min(columns, grid.columns - column), rows: Math.min(rows, grid.rows - row) };
}

const placeOf = (position: Position) => position.split(',').map(Number) as [number, number];

/** Two keys that would share a cell. */
function overlaps(a: Position, first: Key, b: Position, second: Key): boolean {
  const [ax, ay] = placeOf(a);
  const [bx, by] = placeOf(b);
  const [one, two] = [first.size ?? ONE_CELL, second.size ?? ONE_CELL];
  return ax < bx + two.columns && bx < ax + one.columns && ay < by + two.rows && by < ay + one.rows;
}

/** The keys a page shows: its own, then the pinned ones of the other pages. Mirrors `Profile::visible_keys` in Rust. */
export function visibleKeys(page: Page, pages: readonly Page[]): Record<Position, Key> {
  const shown = { ...page.keys };
  for (const other of pages) {
    if (other.id === page.id) continue;
    const pinned = Object.entries(other.keys).filter(([, key]) => key.pinned);
    pinned.sort(([a], [b]) => placeOf(a)[0] - placeOf(b)[0] || placeOf(a)[1] - placeOf(b)[1]);
    for (const [position, key] of pinned) {
      if (!Object.entries(shown).some(([at, own]) => overlaps(position, key, at, own))) shown[position] = key;
    }
  }
  return shown;
}

/** What to draw, in reading order: each key once, then the cells that are free. */
export function layout(page: Page, grid: Grid, pages: readonly Page[]): { position: Position; key: Key | undefined; size: Grid }[] {
  const covered = new Set<Position>();
  const keys = visibleKeys(page, pages);
  for (const [position, key] of Object.entries(keys)) {
    if (!isInsideGrid(position, grid)) continue;
    const [column, row] = placeOf(position);
    const size = keySize(key, position, grid);
    for (let x = 0; x < size.columns; x++) {
      for (let y = 0; y < size.rows; y++) if (x || y) covered.add(toPosition(column + x, row + y));
    }
  }
  return Array.from({ length: grid.rows * grid.columns }, (_, i) => toPosition(i % grid.columns, Math.floor(i / grid.columns)))
    .filter((position) => !covered.has(position))
    .map((position) => {
      const key = keys[position];
      return { position, key, size: key ? keySize(key, position, grid) : ONE_CELL };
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
