import { ChevronLeft, ChevronRight, CornerUpLeft } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { activePage, toPosition, type Grid, type Key, type Page, type Position } from '@shared/model';
import type { Outcome } from '@shared/protocol';
import { gridLayout } from '../components/grid-layout';
import { KeyFace, useKeyLabel } from '../components/key-face';
import { PresentationContext } from '../components/use-presentation';
import { useDeckGestures } from './use-deck-gestures';
import { deckImageUrl, useDeckSocket } from './use-deck-socket';

/** Without an answer after this time, the deck shows the page of the app again. */
const CONFIRM_MS = 1000;
const NOTHING_PRESSED: ReadonlySet<Position> = new Set();

export function DeckView() {
  const { state, feedback, presentation, connected, failed, send } = useDeckSocket();
  const strip = useRef<HTMLDivElement>(null);
  /** The page chosen here, shown before the app confirms it. */
  const [chosen, setChosen] = useState<string | null>(null);
  const activePageId = state?.activePageId;
  useEffect(() => {
    if (!chosen) return;
    // Two quick swipes: the answer to the first one must not undo the second.
    const timer = window.setTimeout(() => setChosen(null), chosen === activePageId ? 0 : CONFIRM_MS);
    return () => window.clearTimeout(timer);
  }, [chosen, activePageId]);

  const shown = state ? { ...state, activePageId: chosen ?? state.activePageId } : null;
  const page = shown ? activePage(shown) : null;
  const roots = state?.profile.pages.filter((candidate) => candidate.parentId === null) ?? [];
  // A folder is alone: its neighbours belong to the page that holds it.
  const pages = page?.parentId ? [page] : roots;
  const index = page ? pages.indexOf(page) : 0;

  const showPage = (pageId: string) => {
    setChosen(pageId);
    send({ type: 'showPage', pageId });
  };
  const step = (offset: number) => {
    const target = roots[(index + offset + roots.length) % roots.length];
    if (target) showPage(target.id);
  };

  const { pressed, handlers } = useDeckGestures({
    strip,
    hasPrevious: index > 0,
    hasNext: index < pages.length - 1,
    onSwipe: step,
    press: (position) => {
      if (!page) return () => undefined;
      const pageId = page.id;
      send({ type: 'keyDown', pageId, position });
      return () => send({ type: 'keyUp', pageId, position });
    },
  });

  if (!state || !page) {
    return (
      <main className="grid h-full place-items-center p-6 text-center text-muted">
        {failed
          ? 'Connexion impossible. Vérifie que Decklet est lancé, puis scanne à nouveau le QR code.'
          : 'Connexion…'}
      </main>
    );
  }

  const { parentId } = page;
  return (
    <PresentationContext value={presentation}>
      <main className="flex h-dvh touch-none flex-col gap-1 overflow-hidden p-3 pb-1">
        <div className="relative min-h-0 flex-1 overflow-hidden" {...handlers}>
          <div
            ref={strip}
            className="deck-strip absolute inset-0"
            style={{ '--page': index, opacity: connected ? 1 : 0.35 }}
          >
            {pages.map((candidate, i) =>
              // The neighbours are ready before the finger moves; the others would be drawn for nothing.
              Math.abs(i - index) <= 1 ? (
                <DeckPage
                  key={candidate.id}
                  page={candidate}
                  grid={state.profile.grid}
                  offset={i}
                  isShown={candidate === page}
                  pressed={candidate === page ? pressed : NOTHING_PRESSED}
                  feedback={feedback}
                />
              ) : null,
            )}
          </div>
        </div>

        <nav className="flex h-14 shrink-0 items-center justify-center gap-2" aria-label="Pages">
          {!connected ? (
            <span role="status" className="text-accent">Connexion perdue, nouvelle tentative…</span>
          ) : parentId ? (
            <button className="flex h-full items-center gap-2 px-6 text-base text-muted" onClick={() => showPage(parentId)}>
              <CornerUpLeft size={20} /> {page.name}
            </button>
          ) : (
            <>
              <button className="deck-arrow" aria-label="Page précédente" disabled={roots.length < 2} onClick={() => step(-1)}>
                <ChevronLeft size={26} />
              </button>
              <span className="min-w-32 truncate text-center text-base text-muted">{page.name}</span>
              <button className="deck-arrow" aria-label="Page suivante" disabled={roots.length < 2} onClick={() => step(1)}>
                <ChevronRight size={26} />
              </button>
            </>
          )}
        </nav>
      </main>
    </PresentationContext>
  );
}

interface DeckPageProps {
  page: Page;
  grid: Grid;
  /** Place in the strip, in pages. */
  offset: number;
  isShown: boolean;
  pressed: ReadonlySet<Position>;
  feedback: ReadonlyMap<string, Outcome>;
}

function DeckPage({ page, grid, offset, isShown, pressed, feedback }: DeckPageProps) {
  const cells = Array.from({ length: grid.rows * grid.columns }, (_, i) =>
    toPosition(i % grid.columns, Math.floor(i / grid.columns)),
  );
  return (
    <div
      className="absolute inset-0 grid place-items-center [container-type:size]"
      style={{ left: `${offset * 100}%`, right: `${offset * -100}%` }}
      inert={!isShown}
    >
      <div data-testid={isShown ? 'deck-grid' : undefined} style={gridLayout(grid, 8)}>
        {cells.map((position) => {
          const keyData = page.keys[position];
          return keyData ? (
            <DeckKey
              key={position}
              position={position}
              keyData={keyData}
              isPressed={pressed.has(position)}
              outcome={feedback.get(keyData.id)}
            />
          ) : (
            <div key={position} className="rounded-[14%] bg-panel" />
          );
        })}
      </div>
    </div>
  );
}

interface DeckKeyProps {
  position: Position;
  keyData: Key;
  isPressed: boolean;
  outcome: Outcome | undefined;
}

function DeckKey({ position, keyData, isPressed, outcome }: DeckKeyProps) {
  const keyLabel = useKeyLabel();
  return (
    <button type="button" data-key={position} data-pressed={isPressed} aria-label={keyLabel(keyData)} className="deck-key min-w-0 rounded-[14%]">
      <KeyFace keyData={keyData} imageUrl={deckImageUrl} outcome={outcome} />
    </button>
  );
}
