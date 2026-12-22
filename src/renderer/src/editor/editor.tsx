import {
  closestCenter, DndContext, DragOverlay, KeyboardSensor, PointerSensor, pointerWithin, useSensor, useSensors,
  type CollisionDetection, type DragEndEvent,
} from '@dnd-kit/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ListedAction } from '@shared/actions';
import { activePage, folderPage, isInsideGrid, type Command, type DeckState, type Key } from '@shared/model';
import type { DiscordState, Outcome, Preferences } from '@shared/protocol';
import { KeyFace } from '../components/key-face';
import { ActionIcon } from '../components/action-icon';
import { PresentationContext, usePresentationState } from '../components/use-presentation';
import { useFeedback } from '../components/use-feedback';
import { ActionPalette } from './action-palette';
import { api, editorImageUrl, errorMessage, type Dispatch } from './api';
import { ConfirmDialog } from './confirm-dialog';
import { GridView } from './grid-view';
import { Inspector } from './inspector';
import { PageStrip } from './page-strip';
import { TopBar } from './top-bar';

/** The user's touch screen, until the deck has a screen of its own. */
const DEFAULT_SCREEN = { width: 1024, height: 600 };

export type DragSource = { kind: 'action'; action: ListedAction } | { kind: 'key'; position: string; keyData: Key };

const collision: CollisionDetection = (args) =>
  args.pointerCoordinates ? pointerWithin(args) : closestCenter(args);

export function Editor() {
  const [state, setState] = useState<DeckState | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [discord, setDiscord] = useState<DiscordState | null>(null);
  const [preferences, setPreferences] = useState<Preferences | null>(null);
  const [dragged, setDragged] = useState<DragSource | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pressed, setPressed] = useState<ReadonlySet<string>>(new Set());
  const [lastResult, setLastResult] = useState<{ keyId: string; outcome: Outcome; message: string } | null>(null);
  /** A command that would delete the content of a folder, waiting for a confirmation. */
  const [risky, setRisky] = useState<Command | null>(null);
  const { feedback, show: showFeedback } = useFeedback();
  const { presentation, receive, reset } = usePresentationState();
  const selectedKeyId = useRef<string | undefined>(undefined);

  useEffect(() => {
    const unsubscribe = api.onEvent((event) => {
      switch (event.type) {
        case 'state':
          return setState(event.state);
        case 'notice':
          return setError(event.message);
        case 'catalog':
        case 'displays':
        case 'plugins':
          return receive(event);
        case 'discord':
          return setDiscord(event.discord);
        case 'feedback':
          showFeedback(event.keyId, event.outcome);
          setLastResult(event);
          // The settings panel already shows the result of the selected key.
          if (event.outcome === 'alert' && event.message && event.keyId !== selectedKeyId.current) setError(event.message);
          return;
        default:
          setPressed((current) => {
            const next = new Set(current);
            const id = `${event.pageId}/${event.position}`;
            if (event.type === 'keyDown') next.add(id);
            else next.delete(id);
            return next;
          });
      }
    });
    const unsubscribePreferences = api.onPreferences(setPreferences);
    Promise.all([api.getPreferences().then(setPreferences), api.getDiscord().then(setDiscord), api.getPresentation().then(reset), api.getState().then(setState)]).catch((reason: unknown) => setError(errorMessage(reason)));
    return () => {
      unsubscribe();
      unsubscribePreferences();
    };
  }, [showFeedback, receive, reset]);

  useEffect(() => {
    if (!error) return;
    const timer = window.setTimeout(() => setError(null), 6000);
    return () => window.clearTimeout(timer);
  }, [error]);

  const send = useCallback((command: Command) => {
    api.dispatch(command).catch((reason: unknown) => setError(errorMessage(reason)));
  }, []);

  // Another page: its own settings come first.
  const shownPageId = state?.activePageId;
  useEffect(() => setSelected(null), [shownPageId]);

  useEffect(() => {
    // Back to the page, unless a dialog is open or a key is being dragged.
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('dialog[open]')) setSelected(null);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const sensors = useSensors(
    // A small distance keeps a plain click a selection.
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    // Space drags, Enter stays the normal click.
    useSensor(KeyboardSensor, {
      keyboardCodes: { start: ['Space'], cancel: ['Escape'], end: ['Space', 'Enter'] },
    }),
  );

  if (!state) return <main className="grid h-full place-items-center text-muted">{error ?? 'Chargement…'}</main>;

  const page = activePage(state);
  const { grid, pages } = state.profile;
  const selection = selected && isInsideGrid(selected, grid) ? selected : null;
  const selectedKey = selection ? page.keys[selection] : undefined;
  selectedKeyId.current = selectedKey?.id;
  const screen = preferences?.screens.find(({ id }) => id === preferences.deckScreen?.id) ?? DEFAULT_SCREEN;

  const dispatch: Dispatch = (command) => {
    if (command.type === 'key.assign' || command.type === 'key.delete') {
      const folder = folderPage(pages, page.keys[command.position]);
      // One key is only the "back" key every folder starts with.
      if (folder && Object.keys(folder.keys).length > 1) return setRisky(command);
    }
    send(command);
  };

  const assign = (position: string, actionId: string) => {
    dispatch({ type: 'key.assign', pageId: page.id, position, actionId });
    setSelected(position);
  };

  const onDragEnd = ({ active, over }: DragEndEvent) => {
    setDragged(null);
    const source = active.data.current as DragSource | undefined;
    if (!source || !over) return;
    const target = String(over.id);
    if (source.kind === 'action') return assign(target, source.action.id);
    if (source.position === target) return;
    dispatch({ type: 'key.move', pageId: page.id, from: source.position, to: target });
    setSelected(target);
  };

  return (
    <PresentationContext value={presentation}>
      <DndContext
        sensors={sensors}
        collisionDetection={collision}
        onDragStart={({ active }) => setDragged((active.data.current as DragSource | undefined) ?? null)}
        onDragCancel={() => setDragged(null)}
        onDragEnd={onDragEnd}
      >
        <div className="grid h-full grid-cols-[17rem_minmax(0,1fr)_24rem] grid-rows-[auto_minmax(0,1fr)]">
          <TopBar state={state} preferences={preferences} dispatch={dispatch} onPreferences={setPreferences} onError={setError} />
          <ActionPalette
            canPlace={selection !== null && !selectedKey}
            onPlace={(actionId) => selection && assign(selection, actionId)}
          />
          <main className="flex min-h-0 min-w-0 flex-col">
            <GridView
              state={state}
              page={page}
              screen={screen}
              selected={selection}
              pressed={pressed}
              feedback={feedback}
              dispatch={dispatch}
              onSelect={setSelected}
              onDelete={(position) => dispatch({ type: 'key.delete', pageId: page.id, position })}
            />
            <PageStrip pages={pages} grid={grid} active={page} dispatch={dispatch} />
          </main>
          <Inspector
            key={selectedKey?.id ?? 'none'}
            state={state}
            discord={discord}
            pageId={page.id}
            position={selection}
            keyData={selectedKey}
            lastResult={lastResult?.keyId === selectedKey?.id ? lastResult : null}
            dispatch={dispatch}
            onError={setError}
          />
        </div>

        <DragOverlay dropAnimation={null}>
          {dragged && (
            <div className="size-24 cursor-grabbing opacity-95" style={{ '--u': '0.55px', '--k': '0.96px' }}>
              {dragged.kind === 'key' ? (
                <KeyFace keyData={dragged.keyData} imageUrl={editorImageUrl} />
              ) : (
                <ActionIcon action={dragged.action} className="size-20 rounded-xl text-4xl" />
              )}
            </div>
          )}
        </DragOverlay>

        {risky && (
          <ConfirmDialog
            title="Supprimer ce dossier ?"
            detail="Les touches qu’il contient seront supprimées définitivement."
            confirmLabel="Supprimer le dossier"
            onConfirm={() => send(risky)}
            onClose={() => setRisky(null)}
          />
        )}

        {error && (
          <div role="alert" className="fixed bottom-5 left-1/2 z-50 max-w-lg -translate-x-1/2 rounded-lg border border-danger/50 bg-panel px-4 py-3 shadow-2xl">
            {error}
          </div>
        )}
      </DndContext>
    </PresentationContext>
  );
}
