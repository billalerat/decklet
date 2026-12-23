import { CornerUpLeft, Layers } from 'lucide-react';
import { useEffect, useState, type CSSProperties, type ReactNode } from 'react';
import { InkImage } from './ink-image';
import { usePresentation } from './use-presentation';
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
  /** All the pages of the profile, for the pinned keys. */
  pages: readonly Page[];
  grid: Grid;
  testId?: string | undefined;
  /** Draws a cell: with its key, or free. `style` places it. */
  children: (position: Position, key: Key | undefined, style: CSSProperties, size: Grid) => ReactNode;
}

export function KeyGrid({ page, pages, grid, testId, children }: KeyGridProps) {
  return (
    <div className="key-grid" data-testid={testId} style={{ '--columns': grid.columns, '--rows': grid.rows }}>
      {layout(page, grid, pages).map(({ position, key, size }) => {
        const [column = 0, row = 0] = position.split(',').map(Number);
        const style = {
          gridColumn: `${column + 1} / span ${size.columns}`,
          gridRow: `${row + 1} / span ${size.rows}`,
        };
        return children(position, key, style, size);
      })}
    </div>
  );
}

interface RailProps {
  pages: Page[];
  active: Page;
  /** False in the editor, where it is only a picture. */
  hasProfiles: boolean;
  imageUrl: (file: string) => string;
  onShowPage: (pageId: string) => void;
  onShowProfiles: () => void;
}

/** Time, pages and profiles. */
export function Rail({ pages, active, hasProfiles, imageUrl, onShowPage, onShowProfiles }: RailProps) {
  const { parentId } = active;
  return (
    <nav className="rail" aria-label="Pages">
      <Clock />
      <Frames />
      <div className="rail-pages">
        {parentId ? (
          <RailButton label="Fermer le dossier" onPress={() => onShowPage(parentId)}>
            <CornerUpLeft size="1.15em" />
          </RailButton>
        ) : (
          pages.length > 1 &&
          pages.map((page, index) => (
            <RailButton key={page.id} label={page.name} isCurrent={page.id === active.id} onPress={() => onShowPage(page.id)}>
              <PageMark page={page} number={index + 1} imageUrl={imageUrl} />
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

/** The icon of a page, or its number. */
function PageMark({ page: { icon }, number, imageUrl }: { page: Page; number: number; imageUrl: (file: string) => string }) {
  if (icon?.kind === 'emoji') return icon.value;
  if (icon?.kind !== 'image') return number;
  if (icon.style === 'ink') return <span className="text-[1.2em]"><InkImage url={imageUrl(icon.file)} /></span>;
  return <img src={imageUrl(icon.file)} alt="" draggable={false} className="size-[64%] rounded-[18%] object-contain" />;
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

/** Images per second of the game in front, on the same screen as the time. */
function Frames() {
  const { frames } = usePresentation();
  if (!frames) return null;
  const { rate, low } = frames;
  return (
    <div className="rail-frames" data-idle={rate === null}>
      <span aria-label="Images par seconde"><b>{rate ?? '–'}</b> FPS</span>
      <span aria-label="1 % les plus lentes"><b>{low ?? '–'}</b> 1 % low</span>
    </div>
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
