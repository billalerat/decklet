import { useCallback, useEffect, useRef, useState, type PointerEvent, type RefObject } from 'react';
import type { Position } from '@shared/model';
import type { KeyButton } from '@shared/protocol';

/** A finger that stays longer than this presses the key. Before, it may still become a swipe. */
const HOLD_MS = 140;
const SWIPE_PX = 14;
/** Share of the width, or speed in pixels per ms, that is enough to change page. */
const SWIPE_FAR = 0.22;
const SWIPE_FAST = 0.45;
/** How much the page follows the finger when there is no other page on that side. */
const EDGE_RESISTANCE = 0.25;
/** A slider shows its finger this long after it left, until the PC says the same. */
const SETTLE_MS = 700;

interface Slider {
  position: Position;
  index: number;
  track: HTMLElement;
  fader: HTMLElement;
  isFlat: boolean;
  /** Between the finger and the middle of the cap: taking the cap by its edge moves nothing. */
  offset: number;
  value: number;
  sent: number;
}

interface Contact {
  startX: number;
  startY: number;
  startTime: number;
  position: Position | null;
  /** waiting: press or swipe, not known yet. held: the key is down. */
  phase: 'waiting' | 'held' | 'swiping' | 'sliding' | 'ignored';
  timer: number | undefined;
  release: (() => void) | undefined;
  /** A button drawn inside the key, pressed instead of the key. */
  button: { element: HTMLElement; position: Position } | undefined;
  slider: Slider | undefined;
}

interface Options {
  /** Moved with the finger. */
  strip: RefObject<HTMLElement | null>;
  hasPrevious: boolean;
  hasNext: boolean;
  /** Presses a key, and returns what releases it, even if the page changed in between. */
  press: (position: Position) => () => void;
  onSwipe: (offset: -1 | 1) => void;
  onSlide: (position: Position, index: number, value: number) => void;
  onButton: (position: Position, button: KeyButton) => void;
}

/**
 * Fingers on the deck: each one presses its own key or moves its own slider, and a horizontal
 * swipe changes page. Keys carry `data-key="column,row"`; what they contain is in `widgets.tsx`.
 */
export function useDeckGestures(options: Options) {
  const [pressed, setPressed] = useState<ReadonlySet<Position>>(new Set());
  const contacts = useRef(new Map<number, Contact>());
  const latest = useRef(options);
  useEffect(() => {
    latest.current = options;
  });

  const refresh = useCallback(() => {
    const keys = [...contacts.current.values()].filter(({ phase, button }) => !button && (phase === 'waiting' || phase === 'held'));
    setPressed(new Set(keys.flatMap(({ position }) => position ?? [])));
  }, []);

  const hold = useCallback((contact: Contact) => {
    window.clearTimeout(contact.timer);
    contact.phase = 'held';
    // A button acts when the finger leaves it, and shows at once that it is pressed.
    if (contact.position && !contact.button) contact.release = latest.current.press(contact.position);
  }, []);

  const drag = (offset: number, isFollowing: boolean) => {
    const strip = latest.current.strip.current;
    if (!strip) return;
    strip.style.transition = isFollowing ? 'none' : '';
    strip.style.setProperty('--drag', `${offset}px`);
  };

  const onPointerDown = (event: PointerEvent<HTMLElement>) => {
    if (event.button !== 0 || contacts.current.has(event.pointerId)) return;
    const target = event.target as HTMLElement;
    const key = target.closest<HTMLElement>('[data-key]');
    const position = key?.dataset['key'] ?? null;
    const button = target.closest<HTMLElement>('[data-button]');
    const slider = position ? startSlider(target, position, event) : undefined;
    const contact: Contact = {
      startX: event.clientX,
      startY: event.clientY,
      startTime: event.timeStamp,
      position: key?.dataset['press'] === 'none' ? null : position,
      phase: slider ? 'sliding' : 'waiting',
      timer: undefined,
      release: undefined,
      button: button && position ? { element: button, position } : undefined,
      slider,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
    if (contact.button) contact.button.element.dataset['active'] = 'true';
    if (slider) {
      show(slider);
      send(slider);
    } else {
      const canSwipe = latest.current.hasPrevious || latest.current.hasNext;
      // With another finger already down, or nowhere to go, there is nothing to wait for.
      if (!canSwipe || contacts.current.size > 0) hold(contact);
      else contact.timer = window.setTimeout(() => hold(contact), HOLD_MS);
    }
    contacts.current.set(event.pointerId, contact);
    refresh();
  };

  const send = (slider: Slider) => {
    if (Math.abs(slider.value - slider.sent) < 0.002) return;
    slider.sent = slider.value;
    latest.current.onSlide(slider.position, slider.index, slider.value);
  };

  const onPointerMove = (event: PointerEvent<HTMLElement>) => {
    const contact = contacts.current.get(event.pointerId);
    if (!contact) return;
    if (contact.slider) {
      contact.slider.value = valueAt(contact.slider, event);
      show(contact.slider);
      send(contact.slider);
      return;
    }
    const x = event.clientX - contact.startX;
    if (contact.phase === 'waiting') {
      const y = event.clientY - contact.startY;
      if (Math.max(Math.abs(x), Math.abs(y)) < SWIPE_PX) return;
      window.clearTimeout(contact.timer);
      contact.phase = Math.abs(x) > Math.abs(y) ? 'swiping' : 'ignored';
      if (contact.button) delete contact.button.element.dataset['active'];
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
    if (contact.slider) return letGo(contact.slider);
    if (contact.phase === 'waiting' && !isCancelled) hold(contact); // a quick tap
    contact.release?.();
    if (contact.button) {
      const { element, position } = contact.button;
      delete element.dataset['active'];
      const isPressed = contact.phase === 'held' && !isCancelled;
      if (isPressed) latest.current.onButton(position, JSON.parse(element.dataset['button'] ?? 'null') as KeyButton);
    }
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

function startSlider(target: HTMLElement, position: Position, event: PointerEvent): Slider | undefined {
  const track = target.closest<HTMLElement>('[data-slider]');
  const fader = track?.closest<HTMLElement>('.fader');
  const cap = track?.querySelector('.fader-cap')?.getBoundingClientRect();
  if (!track || !fader || !cap) return undefined;
  const isFlat = fader.closest<HTMLElement>('.panel-mixer')?.dataset['flat'] === 'true';
  const value = Number(getComputedStyle(fader).getPropertyValue('--level'));
  const distance = isFlat ? event.clientX - (cap.left + cap.width / 2) : event.clientY - (cap.top + cap.height / 2);
  const isOnCap = Math.abs(distance) <= (isFlat ? cap.width : cap.height) / 2 + 4;
  const slider: Slider = { position, index: Number(track.dataset['slider']), track, fader, isFlat, offset: isOnCap ? distance : 0, value, sent: value };
  if (!isOnCap) slider.value = valueAt(slider, event);
  return slider;
}

function valueAt({ track, isFlat, offset }: Slider, event: PointerEvent): number {
  const box = track.getBoundingClientRect();
  const value = isFlat ? (event.clientX - offset - box.left) / box.width : (box.bottom - event.clientY + offset) / box.height;
  return Math.round(Math.min(1, Math.max(0, value)) * 1000) / 1000;
}

/** Written on the element itself: the answer to a finger does not wait for React. */
function show({ fader, value }: Slider) {
  window.clearTimeout(Number(fader.dataset['settling']));
  fader.dataset['held'] = 'true';
  fader.style.setProperty('--held', String(value));
}

function letGo({ fader }: Slider) {
  const timer = window.setTimeout(() => {
    delete fader.dataset['held'];
    delete fader.dataset['settling'];
  }, SETTLE_MS);
  fader.dataset['settling'] = String(timer);
}
