import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import type { Point } from '@dove/contract';
import { Icon, ScreenPointer } from '#ui/kit';
import { LINGER_MS, along, flight, type CursorMark } from './view';

/** Marks and glows leave within 90 ms of the person taking over. */
export const fade = (taken: boolean): CSSProperties =>
  taken ? { opacity: 0, transitionProperty: 'opacity', transitionDuration: '80ms' } : {};

const reduced = () =>
  typeof window.matchMedia === 'function' &&
  window.matchMedia('(prefers-reduced-motion: reduce)').matches;

type Flight = {
  readonly from: Point;
  readonly to: Point;
  readonly ms: number;
  readonly play: Animation | null;
};

// Its keyframes are even in time, so the time flown says how far along the arc it is.
function reached({ from, to, ms, play }: Flight) {
  const flown = play?.currentTime;
  return typeof flown === 'number' ? along(from, to, Math.min(1, flown / ms)) : to;
}

const STEPS = 24;
const frames = (from: Point, to: Point) =>
  Array.from({ length: STEPS + 1 }, (_, i) => {
    const { x_pt, y_pt } = along(from, to, i / STEPS);
    return { transform: `translate(${x_pt}px, ${y_pt}px)` };
  });

// It flies to `at` from where it is, or the first time from `from`. It has arrived once it lands, or at
// once with less motion or nowhere to go: only then does a press show, and an ended run's wait start.
// Stopped, it holds where it is and does not land until it goes on.
function useFlight(at: Point, from: Point | undefined, stopped: boolean) {
  const el = useRef<HTMLDivElement>(null);
  const flying = useRef<Flight | null>(null);
  const target = `${at.x_pt} ${at.y_pt}`;
  const [landed, setLanded] = useState({ target, yes: false });
  if (landed.target !== target) setLanded({ target, yes: false });
  useLayoutEffect(() => {
    const before = flying.current;
    const start = before === null ? (from ?? at) : reached(before);
    before?.play?.cancel();
    const node = el.current;
    const still = node === null || reduced() || (start.x_pt === at.x_pt && start.y_pt === at.y_pt);
    const { ms } = flight(start, at);
    const play = still ? null : node.animate(frames(start, at), { duration: ms, easing: 'linear' });
    flying.current = { from: start, to: at, ms, play };
    if (play === null) return setLanded({ target, yes: true });
    play.onfinish = () => setLanded({ target, yes: true });
    // A new target while it is stopped waits where it is, as the stop says.
    if (stopped) play.pause();
  }, [target]);
  // Cleared too, so an effect run twice on mount starts its first flight again.
  useLayoutEffect(
    () => () => {
      flying.current?.play?.cancel();
      flying.current = null;
    },
    [],
  );
  // Only a flight on its way stops: a landed one played again would fly it twice.
  useLayoutEffect(() => {
    const play = flying.current?.play;
    if (stopped && play?.playState === 'running') play.pause();
    else if (!stopped && play?.playState === 'paused') play.play();
  }, [stopped]);
  return { el, arrived: landed.target === target && landed.yes };
}

// An ended run's cursor waits where it arrived, then fades by itself.
function useLingered(ending: boolean, arrived: boolean) {
  const [over, setOver] = useState(false);
  if (over && !ending) setOver(false);
  useEffect(() => {
    if (!ending || !arrived) return undefined;
    const done = setTimeout(() => setOver(true), LINGER_MS);
    return () => clearTimeout(done);
  }, [ending, arrived]);
  return over && ending;
}

// Tag text is 13 medium, about 7.2 points a letter, with 11 each side. Near the right edge it sits to the left.
const tagSide = (x: number, tag: string, width: number) =>
  x + 28 + tag.length * 7.2 + 22 > width - 8 ? 'left' : 'right';

type Props = {
  readonly cursor: CursorMark;
  readonly taken: boolean;
  readonly width: number;
  /** It has left the view: it fades where it is. */
  readonly leaving?: boolean;
};

/** dove's own cursor. It carries the light, and its tag says what it is doing. */

export function Cursor({ cursor, taken, width, leaving: left = false }: Props) {
  const { el, arrived } = useFlight(cursor.at, cursor.from, taken || left);
  const lingered = useLingered(cursor.ending === true, arrived);
  const leaving = left || lingered;
  const { x_pt: x, y_pt: y } = cursor.at;
  const lit = cursor.lit && !taken;
  const here = `translate(${x}px, ${y}px)`;
  const place = leaving
    ? { transform: here, opacity: 0, transitionProperty: 'opacity', transitionDuration: '160ms' }
    : { transform: here };
  return (
    <div ref={el} className={cursor.lit ? 'cur lit agent' : 'cur rest'} style={place}>
      {/* A new place is a new node, so with less motion it can fade in there instead of travelling. */}
      <div className="at" key={`${x} ${y}`}>
        {cursor.pressed && arrived && (
          <div data-fade style={fade(taken)}>
            <i className="press" />
          </div>
        )}
        {cursor.lit && (
          <div data-fade style={fade(!lit)}>
            <ScreenPointer size={32} strokeWidth={5} className="gl" />
          </div>
        )}
        <ScreenPointer size={24} strokeWidth={1.7} className="glyph" />
        {cursor.paused === true && (
          <div className="wait" data-fade style={fade(taken)}>
            <Icon name="pause" size={12} />
          </div>
        )}
        {cursor.tag !== undefined && (
          <div
            className={`tag ${tagSide(x, cursor.tag, width)}`}
            data-side={tagSide(x, cursor.tag, width)}
            data-fade
            style={fade(taken)}
          >
            {cursor.tag}
          </div>
        )}
      </div>
    </div>
  );
}
