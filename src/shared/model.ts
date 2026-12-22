import { FOLDER_ACTION } from './actions';

/** Mirrors `src-tauri/src/model.rs`, which validates everything it receives. */

export const GRID_LIMITS = { minColumns: 1, maxColumns: 12, minRows: 1, maxRows: 8 } as const;

export interface Grid {
  columns: number;
  rows: number;
}

/** "column,row", zero-based. Same coordinates as the Stream Deck SDK. */
export type Position = string;

export type Icon = { kind: 'default' } | { kind: 'emoji'; value: string } | { kind: 'image'; file: string };

export type ActionSettings = Record<string, unknown>;

export interface Key {
  id: string;
  actionId: string;
  title: string;
  icon: Icon;
  background: string;
  settings: ActionSettings;
  /** Current state of a plugin action that has several. */
  state: number;
}

export interface Page {
  id: string;
  name: string;
  /** Set for folders: the page that holds the folder key. */
  parentId: string | null;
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
  | { type: 'page.delete'; pageId: string }
  | { type: 'page.activate'; pageId: string }
  | { type: 'key.assign'; pageId: string; position: Position; actionId: string }
  | { type: 'key.move'; pageId: string; from: Position; to: Position }
  | { type: 'key.update'; pageId: string; position: Position; patch: KeyPatch }
  | { type: 'key.delete'; pageId: string; position: Position };

export function toPosition(column: number, row: number): Position {
  return `${column},${row}`;
}

export function isInsideGrid(position: Position, grid: Grid): boolean {
  const [column = -1, row = -1] = position.split(',').map(Number);
  return column >= 0 && row >= 0 && column < grid.columns && row < grid.rows;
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
