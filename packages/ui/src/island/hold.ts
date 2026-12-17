import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';

export type HoldHandlers = {
  /** The button is being held; the fill runs while this is true. */
  readonly holding: boolean;
  /** Let go too early, a moment ago. */
  readonly nudge: boolean;
  readonly onPointerDown: (e: PointerEvent) => void;
  readonly onPointerUp: () => void;
  readonly onPointerLeave: () => void;
  readonly onPointerCancel: () => void;
  readonly onKeyDown: (e: KeyboardEvent) => void;
  readonly onKeyUp: (e: KeyboardEvent) => void;
  readonly onBlur: () => void;
};

type Timer = ReturnType<typeof setTimeout> | undefined;

// "Keep holding" shows for a moment after letting go too early.
function useNudge() {
  const [nudge, setNudge] = useState(false);
  const timer = useRef<Timer>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const show = (on: boolean) => {
    clearTimeout(timer.current);
    setNudge(on);
    if (on) timer.current = setTimeout(() => setNudge(false), 1600);
  };
  return { nudge, show };
}

const bind = (
  holding: boolean,
  nudge: boolean,
  start: () => void,
  release: () => void,
): HoldHandlers => ({
  holding,
  nudge,
  onPointerDown: (e) => {
    if (e.button === 0) start();
  },
  onPointerUp: release,
  onPointerLeave: release,
  onPointerCancel: release,
  onBlur: release,
  onKeyDown: (e) => {
    if (e.key === 'Escape') release();
    if (e.key !== 'Enter' || !e.metaKey) return;
    e.preventDefault();
    if (!e.repeat) start();
  },
  onKeyUp: (e) => {
    if (e.key === 'Enter' || e.key === 'Meta') release();
  },
});

/**
 * Hold to answer. Held for `ms` it calls `onHeld` once. Letting go, leaving, losing focus or
 * Escape cancel it, taps never add up, key repeat never restarts it, and a press that was down
 * when `id` changed must be let go before the next card can be held.
 */
export function useHold({
  id,
  ms,
  onHeld,
}: {
  id: string;
  ms: number;
  onHeld: () => void;
}): HoldHandlers {
  const [holding, setHolding] = useState(false);
  const { nudge, show } = useNudge();
  const timer = useRef<Timer>(undefined);
  const down = useRef(false);
  const blocked = useRef(false);
  const held = useRef(onHeld);
  useLayoutEffect(() => {
    held.current = onHeld;
  });

  const clear = () => {
    clearTimeout(timer.current);
    timer.current = undefined;
    setHolding(false);
  };
  const start = () => {
    if (blocked.current || down.current) return;
    down.current = true;
    setHolding(true);
    show(false);
    timer.current = setTimeout(() => {
      timer.current = undefined;
      blocked.current = true;
      setHolding(false);
      held.current();
    }, ms);
  };
  const release = () => {
    const early = timer.current !== undefined;
    down.current = false;
    blocked.current = false;
    clear();
    if (early) show(true);
  };

  // Runs in the same commit as the new card, before any timer can fire for it.
  useLayoutEffect(() => {
    if (down.current) blocked.current = true;
    clear();
  }, [id]);
  useEffect(() => () => clearTimeout(timer.current), []);
  return bind(holding, nudge, start, release);
}
