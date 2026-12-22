import { createContext, useCallback, useContext, useState } from 'react';
import { BUILTIN_ACTIONS, type PluginAction } from '@shared/actions';
import type { DeckEvent, Display, PluginInfo, Presentation } from '@shared/protocol';

interface PresentationState {
  actions: PluginAction[];
  displays: ReadonlyMap<string, Display>;
  plugins: PluginInfo[];
}

const EMPTY: PresentationState = { actions: [], displays: new Map(), plugins: [] };

export const PresentationContext = createContext<PresentationState>(EMPTY);

const merge = (current: ReadonlyMap<string, Display>, changes: Display[]) => {
  const next = new Map(current);
  for (const display of changes) next.set(display.keyId, display);
  return next;
};

/** Collects what plugins publish. Give the result to `PresentationContext`. */
export function usePresentationState() {
  const [presentation, setPresentation] = useState(EMPTY);

  const receive = useCallback((event: DeckEvent) => {
    if (event.type === 'catalog') setPresentation((current) => ({ ...current, actions: event.actions }));
    if (event.type === 'plugins') setPresentation((current) => ({ ...current, plugins: event.plugins }));
    if (event.type === 'displays') {
      setPresentation((current) => ({ ...current, displays: merge(current.displays, event.displays) }));
    }
  }, []);

  const reset = useCallback(({ actions, displays, plugins }: Presentation) => {
    setPresentation({ actions, plugins, displays: merge(new Map(), displays) });
  }, []);

  return { presentation, receive, reset };
}

export function usePresentation() {
  return useContext(PresentationContext);
}

/** Name of an action, built-in or not. Undefined when its plugin is missing. */
export function useActionName(): (id: string) => string | undefined {
  const { actions } = usePresentation();
  return (id) => (BUILTIN_ACTIONS.find((a) => a.id === id) ?? actions.find((a) => a.id === id))?.name;
}
