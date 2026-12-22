import { useCallback, useEffect, useRef, useState, type PointerEvent, type RefObject } from 'react';
import type { Position } from '@shared/model';

/** A finger that stays longer than this presses the key. Before, it may still become a swipe. */
const HOLD_MS = 140;
const SWIPE_PX = 14;
/** Share of the width, or speed in pixels per ms, that is enough to change page. */
const SWIPE_FAR = 0.22;
const SWIPE_FAST = 0.45;
/** How much the page follows the finger when there is no other page on that side. */
const EDGE_RESISTANCE = 0.25;

interface Contact {
  startX: number;
  startY: number;
  startTime: number;
  position: Position | null;
  /** waiting: press or swipe, not known yet. held: the key is down. */
  phase: 'waiting' | 'held' | 'swiping' | 'ignored';
  timer: number | undefined;
  release: (() => void) | undefined;
}

interface Options {
  /** Moved with the finger. */
  strip: RefObject<HTMLElement | null>;
  hasPrevious: boolean;
  hasNext: boolean;
  /** Presses a key, and returns what releases it, even if the page changed in between. */
  press: (position: Position) => () => void;
  onSwipe: (offset: -1 | 1) => void;
}

/**
 * Fingers on the deck: each one presses its own key, and a horizontal swipe changes page.
 * Keys carry `data-key="column,row"`.
 */
export function useDeckGestures(options: Options) {
  const [pressed, setPressed] = useState<ReadonlySet<Position>>(new Set());
  const contacts = useRef(new Map<number, Contact>());
  const latest = useRef(options);
  useEffect(() => {
    latest.current = options;
  });

  const refresh = useCallback(() => {
    const keys = [...contacts.current.values()].filter(({ phase }) => phase === 'waiting' || phase === 'held');
    setPressed(new Set(keys.flatMap(({ position }) => position ?? [])));
  }, []);

  const hold = useCallback((contact: Contact) => {
    window.clearTimeout(contact.timer);
    contact.phase = 'held';
    if (contact.position) contact.release = latest.current.press(contact.position);
  }, []);

  const drag = (offset: number, isFollowing: boolean) => {
    const strip = latest.current.strip.current;
    if (!strip) return;
    strip.style.transition = isFollowing ? 'none' : '';
    strip.style.setProperty('--drag', `${offset}px`);
  };

  const onPointerDown = (event: PointerEvent<HTMLElement>) => {
    if (event.button !== 0 || contacts.current.has(event.pointerId)) return;
    const key = (event.target as HTMLElement).closest<HTMLElement>('[data-key]');
    const contact: Contact = {
      startX: event.clientX,
      startY: event.clientY,
      startTime: event.timeStamp,
      position: key?.dataset['key'] ?? null,
      phase: 'waiting',
      timer: undefined,
      release: undefined,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
    const canSwipe = latest.current.hasPrevious || latest.current.hasNext;
    // With another finger already down, or nowhere to go, there is nothing to wait for.
    if (!canSwipe || contacts.current.size > 0) hold(contact);
    else contact.timer = window.setTimeout(() => hold(contact), HOLD_MS);
    contacts.current.set(event.pointerId, contact);
    refresh();
  };

  const onPointerMove = (event: PointerEvent<HTMLElement>) => {
    const contact = contacts.current.get(event.pointerId);
    if (!contact) return;
    const x = event.clientX - contact.startX;
    if (contact.phase === 'waiting') {
      const y = event.clientY - contact.startY;
      if (Math.max(Math.abs(x), Math.abs(y)) < SWIPE_PX) return;
      window.clearTimeout(contact.timer);
      contact.phase = Math.abs(x) > Math.abs(y) ? 'swiping' : 'ignored';
      refresh();
    }
    if (contact.phase !== 'swiping') return;
    const { hasPrevious, hasNext } = latest.current;
    drag((x > 0 ? hasPrevious : hasNext) ? x : x * EDGE_RESISTANCE, true);
  };

  const finish = (event: PointerEvent<HTMLElement>, isCancelled: boolean) => {
    const contact = contacts.current.get(event.pointerId);
    if (!contact) return;
    contacts.current.delete(event.pointerId);
    window.clearTimeout(contact.timer);
    if (contact.phase === 'waiting' && !isCancelled) hold(contact); // a quick tap
    contact.release?.();
    if (contact.phase === 'swiping') {
      const x = event.clientX - contact.startX;
      const isFar = Math.abs(x) > event.currentTarget.clientWidth * SWIPE_FAR;
      const isFast = Math.abs(x) / Math.max(1, event.timeStamp - contact.startTime) > SWIPE_FAST;
      drag(0, false);
      if (!isCancelled && (isFar || isFast)) latest.current.onSwipe(x > 0 ? -1 : 1);
    }
    refresh();
  };

  useEffect(() => {
    const active = contacts.current;
    return () => active.forEach((contact) => {
      window.clearTimeout(contact.timer);
      contact.release?.();
    });
  }, []);

  return {
    pressed,
    handlers: {
      onPointerDown,
      onPointerMove,
      onPointerUp: (event: PointerEvent<HTMLElement>) => finish(event, false),
      onPointerCancel: (event: PointerEvent<HTMLElement>) => finish(event, true),
    },
  };
}
