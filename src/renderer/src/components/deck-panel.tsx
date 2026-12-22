import { CornerUpLeft, Layers } from 'lucide-react';
import { useEffect, useState, type CSSProperties, type ReactNode } from 'react';
import { layout, type Grid, type Page, type Position, type Key } from '@shared/model';

/** The dark case of the deck. Everything in it is measured from its own size. */
export function DeckPanel({ children, rail }: { children: ReactNode; rail: ReactNode }) {
  return (
    <div className="deck-scale">
      <div className={rail ? 'deck' : 'deck deck-bare'}>
        <div className="deck-window">{children}</div>
        {rail}
      </div>
    </div>
  );
}

interface KeyGridProps {
  page: Page;
  grid: Grid;
  testId?: string | undefined;
  /** Draws a cell: with its key, or free. `style` places it. */
  children: (position: Position, key: Key | undefined, style: CSSProperties) => ReactNode;
}

export function KeyGrid({ page, grid, testId, children }: KeyGridProps) {
  return (
    <div className="key-grid" data-testid={testId} style={{ '--columns': grid.columns, '--rows': grid.rows }}>
      {layout(page, grid).map(({ position, key, size }) => {
        const [column = 0, row = 0] = position.split(',').map(Number);
        return children(position, key, {
          gridColumn: `${column + 1} / span ${size.columns}`,
          gridRow: `${row + 1} / span ${size.rows}`,
        });
      })}
    </div>
  );
}

interface RailProps {
  pages: Page[];
  active: Page;
  /** False in the editor, where it is only a picture. */
  hasProfiles: boolean;
  onShowPage: (pageId: string) => void;
  onShowProfiles: () => void;
}

/** Time, pages and profiles. */
export function Rail({ pages, active, hasProfiles, onShowPage, onShowProfiles }: RailProps) {
  const { parentId } = active;
  return (
    <nav className="rail" aria-label="Pages">
      <Clock />
      <div className="rail-pages">
        {parentId ? (
          <RailButton label="Fermer le dossier" onPress={() => onShowPage(parentId)}>
            <CornerUpLeft size="1.15em" />
          </RailButton>
        ) : (
          pages.length > 1 &&
          pages.map((page, index) => (
            <RailButton key={page.id} label={page.name} isCurrent={page.id === active.id} onPress={() => onShowPage(page.id)}>
              {index + 1}
            </RailButton>
          ))
        )}
      </div>
      {hasProfiles && (
        <button type="button" className="rail-button" aria-label="Profils" onClick={onShowProfiles}>
          <span><Layers size="1.1em" strokeWidth={1.75} /></span>
        </button>
      )}
    </nav>
  );
}

interface RailButtonProps {
  label: string;
  isCurrent?: boolean;
  onPress: () => void;
  children: ReactNode;
}

function RailButton({ label, isCurrent = false, onPress, children }: RailButtonProps) {
  return (
    <button
      type="button"
      className="rail-button"
      aria-label={label}
      aria-current={isCurrent ? 'page' : undefined}
      // Showing the same page twice does nothing: no need to wait for the finger to leave.
      onPointerDown={(event) => event.button === 0 && onPress()}
      onClick={onPress}
    >
      <span>{children}</span>
    </button>
  );
}

function Clock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setTimeout(() => setNow(new Date()), 60_000 - (now.getTime() % 60_000));
    return () => window.clearTimeout(timer);
  }, [now]);
  return (
    <time className="rail-clock">
      {now.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })}
    </time>
  );
}
