import { ChevronLeft, ChevronRight, CornerUpLeft } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { activePage, toPosition, type Key } from '@shared/model';
import type { Outcome } from '@shared/protocol';
import { gridLayout } from '../components/grid-layout';
import { KeyFace, useKeyLabel } from '../components/key-face';
import { PresentationContext } from '../components/use-presentation';
import { deckImageUrl, useDeckSocket } from './use-deck-socket';

export function DeckView() {
  const { state, feedback, presentation, connected, failed, send } = useDeckSocket();

  if (!state) {
    return (
      <main className="grid h-full place-items-center p-6 text-center text-muted">
        {failed
          ? 'Connexion impossible. Vérifie que Decklet est lancé, puis scanne à nouveau le QR code.'
          : 'Connexion…'}
      </main>
    );
  }

  const page = activePage(state);
  const { grid } = state.profile;
  const { parentId } = page;
  const pages = state.profile.pages.filter((p) => p.parentId === null);
  const index = pages.indexOf(page);
  const show = (offset: number) => {
    const target = pages[(index + offset + pages.length) % pages.length];
    if (target) send({ type: 'showPage', pageId: target.id });
  };

  const cells = Array.from({ length: grid.rows * grid.columns }, (_, i) =>
    toPosition(i % grid.columns, Math.floor(i / grid.columns)),
  );

  return (
    <PresentationContext value={presentation}>
      <main className="flex h-dvh flex-col gap-2 overflow-hidden p-3" style={{ touchAction: 'none' }}>
        <div className="grid min-h-0 flex-1 place-items-center [container-type:size]">
          <div
            data-testid="deck-grid"
            className="transition-opacity"
            style={{ ...gridLayout(grid, 8), opacity: connected ? 1 : 0.35 }}
          >
            {cells.map((position) => {
              const keyData = page.keys[position];
              return keyData ? (
                <DeckKey
                  key={`${page.id}/${position}`}
                  keyData={keyData}
                  outcome={feedback.get(keyData.id)}
                  onPress={() => send({ type: 'keyDown', pageId: page.id, position })}
                  onRelease={() => send({ type: 'keyUp', pageId: page.id, position })}
                />
              ) : (
                <div key={`${page.id}/${position}`} className="rounded-[14%] bg-panel" />
              );
            })}
          </div>
        </div>

        <nav className="flex h-10 items-center justify-center gap-3" aria-label="Pages">
          {connected && parentId ? (
            <button
              className="flex h-full items-center gap-2 px-4 text-muted"
              onClick={() => send({ type: 'showPage', pageId: parentId })}
            >
              <CornerUpLeft size={18} /> {page.name}
            </button>
          ) : connected ? (
            <>
              <button className="icon-button" aria-label="Page précédente" disabled={pages.length < 2} onClick={() => show(-1)}>
                <ChevronLeft size={20} />
              </button>
              <span className="min-w-24 truncate text-center text-muted">{page.name}</span>
              <button className="icon-button" aria-label="Page suivante" disabled={pages.length < 2} onClick={() => show(1)}>
                <ChevronRight size={20} />
              </button>
            </>
          ) : (
            <span role="status" className="text-accent">Connexion perdue, nouvelle tentative…</span>
          )}
        </nav>
      </main>
    </PresentationContext>
  );
}

interface DeckKeyProps {
  keyData: Key;
  outcome: Outcome | undefined;
  onPress: () => void;
  onRelease: () => void;
}

function DeckKey({ keyData, outcome, onPress, onRelease }: DeckKeyProps) {
  const [pressed, setPressed] = useState(false);
  const keyLabel = useKeyLabel();
  // The release must match the press, even if the page changed in between.
  const release = useRef<(() => void) | null>(null);

  const down = () => {
    if (release.current) return;
    release.current = onRelease;
    setPressed(true);
    onPress();
  };
  const up = () => {
    release.current?.();
    release.current = null;
    setPressed(false);
  };
  useEffect(() => () => release.current?.(), []);

  return (
    <button
      type="button"
      aria-label={keyLabel(keyData)}
      className="min-w-0 rounded-[14%] transition-transform duration-75"
      style={{ transform: pressed ? 'scale(0.93)' : undefined, filter: pressed ? 'brightness(1.3)' : undefined }}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        down();
      }}
      onPointerUp={up}
      onPointerCancel={up}
      onContextMenu={(event) => event.preventDefault()}
      onKeyDown={(event) => (event.key === 'Enter' || event.key === ' ') && down()}
      onKeyUp={(event) => (event.key === 'Enter' || event.key === ' ') && up()}
      onBlur={up}
    >
      <KeyFace keyData={keyData} imageUrl={deckImageUrl} outcome={outcome} />
    </button>
  );
}
