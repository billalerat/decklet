import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { MIXER_ACTION } from '@shared/actions';
import { activePage, type Grid, type Key, type Page, type Position } from '@shared/model';
import type { Outcome } from '@shared/protocol';
import { DeckPanel, KeyGrid, Rail } from '../components/deck-panel';
import { KeyFace, useKeyLabel } from '../components/key-face';
import { PresentationContext } from '../components/use-presentation';
import { useDeckGestures } from './use-deck-gestures';
import { deckImageUrl, useDeckSocket } from './use-deck-socket';

/** Without an answer after this time, the deck shows the page of the app again. */
const CONFIRM_MS = 1000;

export function DeckView() {
  const { state, feedback, presentation, connected, failed, send } = useDeckSocket();
  const strip = useRef<HTMLDivElement>(null);
  const [isChoosing, setIsChoosing] = useState(false);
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
    setIsChoosing(false);
    if (pageId === page?.id) return;
    setChosen(pageId);
    send({ type: 'showPage', pageId });
  };

  const { pressed, handlers } = useDeckGestures({
    strip,
    hasPrevious: index > 0,
    hasNext: index < pages.length - 1,
    onSwipe: (offset) => {
      const target = pages[index + offset];
      if (target) showPage(target.id);
    },
    press: (position) => {
      if (!page) return () => undefined;
      const pageId = page.id;
      send({ type: 'keyDown', pageId, position });
      return () => send({ type: 'keyUp', pageId, position });
    },
    onSlide: (position, index, value) => page && send({ type: 'slide', pageId: page.id, position, index, value }),
    onButton: (position, button) => page && send({ type: 'button', pageId: page.id, position, button }),
  });

  if (!state || !page) {
    return (
      <main className="deck-scale">
        <p className="deck !flex items-center justify-center p-6 text-center">
          {failed ? 'Connexion impossible. Vérifie que Decklet est lancé.' : 'Connexion…'}
        </p>
      </main>
    );
  }

  const { grid } = state.profile;
  const drawPage = (candidate: Page, offset: number) => {
    const isShown = candidate === page;
    return (
      <div key={candidate.id} className="deck-page" style={{ left: `${offset * 100}%`, right: `${offset * -100}%` }} inert={!isShown} aria-hidden={!isShown}>
        <KeyGrid page={candidate} pages={state.profile.pages} grid={grid} testId={isShown ? 'deck-grid' : undefined}>
          {(position, key, style, size) =>
            key ? (
              <DeckKey
                key={position}
                position={position}
                keyData={key}
                style={style}
                size={size}
                isPressed={isShown && pressed.has(position)}
                outcome={feedback.get(key.id)}
              />
            ) : (
              <div key={position} className="slot" style={style} />
            )
          }
        </KeyGrid>
      </div>
    );
  };

  return (
    <PresentationContext value={presentation}>
      <main className="h-dvh touch-none">
        <DeckPanel
          rail={
            <Rail
              pages={roots}
              active={page}
              hasProfiles={state.profiles.length > 1}
              imageUrl={deckImageUrl}
              onShowPage={showPage}
              onShowProfiles={() => setIsChoosing((current) => !current)}
            />
          }
        >
          <div className="absolute inset-0" {...handlers}>
            <div ref={strip} className="deck-strip" style={{ '--page': index, opacity: connected ? 1 : 0.35 }}>
              {/* The neighbours are ready before the finger moves; the others would be drawn for nothing. */}
              {pages.map((candidate, offset) => Math.abs(offset - index) <= 1 && drawPage(candidate, offset))}
            </div>
          </div>
          {!connected && (
            <p role="status" className="absolute inset-0 grid place-items-center text-center">
              Connexion perdue, nouvelle tentative…
            </p>
          )}
          {isChoosing && (
            <div className="drawer" role="group" aria-label="Choisir un profil" onClick={() => setIsChoosing(false)}>
              {state.profiles.map(({ id, name }) => (
                <button
                  key={id}
                  type="button"
                  className="drawer-item truncate"
                  aria-current={id === state.profile.id}
                  onClick={() => id !== state.profile.id && send({ type: 'showProfile', profileId: id })}
                >
                  {name}
                </button>
              ))}
            </div>
          )}
        </DeckPanel>
      </main>
    </PresentationContext>
  );
}

interface DeckKeyProps {
  position: Position;
  keyData: Key;
  style: CSSProperties;
  size: Grid;
  isPressed: boolean;
  outcome: Outcome | undefined;
}

function DeckKey({ position, keyData, style, size, isPressed, outcome }: DeckKeyProps) {
  const keyLabel = useKeyLabel();
  // The sliders of a mixer answer to fingers one by one: there is no key to press, nor a button to read out as one.
  if (keyData.actionId === MIXER_ACTION) {
    return (
      <div data-key={position} data-press="none" role="group" aria-label={keyLabel(keyData)} className="min-h-0 min-w-0" style={style}>
        <KeyFace keyData={keyData} size={size} imageUrl={deckImageUrl} />
      </div>
    );
  }
  return (
    <button type="button" data-key={position} aria-label={keyLabel(keyData)} className="min-h-0 min-w-0" style={style}>
      <KeyFace keyData={keyData} size={size} imageUrl={deckImageUrl} isPressed={isPressed} outcome={outcome} />
    </button>
  );
}
