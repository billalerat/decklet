import { useCallback, useEffect, useRef, useState } from 'react';
import type { Outcome } from '@shared/protocol';

const VISIBLE_MS = 1500;

/** Outcome to show for a moment on each key, by key id. */
export function useFeedback() {
  const [feedback, setFeedback] = useState<ReadonlyMap<string, Outcome>>(new Map());
  const timers = useRef(new Map<string, number>());

  const show = useCallback((keyId: string, outcome: Outcome) => {
    window.clearTimeout(timers.current.get(keyId));
    setFeedback((current) => new Map(current).set(keyId, outcome));
    timers.current.set(
      keyId,
      window.setTimeout(() => {
        setFeedback((current) => {
          const next = new Map(current);
          next.delete(keyId);
          return next;
        });
      }, VISIBLE_MS),
    );
  }, []);

  useEffect(() => {
    const running = timers.current;
    return () => running.forEach((timer) => window.clearTimeout(timer));
  }, []);

  return { feedback, show };
}
