import type { Action, Point, Rect, RunId } from '@dove/contract';
import type { CursorMark, Mark, OverlayView } from '@dove/ui/overlay';
import type { RunState } from '#desktop/run/state.js';
import { asking } from '#desktop/run/view.js';
import { stepText } from '#desktop/words/line.js';

const meets = (a: Rect, b: Rect) =>
  a.x_pt < b.x_pt + b.width_pt &&
  b.x_pt < a.x_pt + a.width_pt &&
  a.y_pt < b.y_pt + b.height_pt &&
  b.y_pt < a.y_pt + a.height_pt;

const ringOn = (display: Rect, ring: 'target' | 'highlight', bounds: Rect): Mark[] =>
  meets(bounds, display)
    ? [
        {
          kind: 'ring',
          ring,
          bounds: { ...bounds, x_pt: bounds.x_pt - display.x_pt, y_pt: bounds.y_pt - display.y_pt },
        },
      ]
    : [];

// The engine sends an empty rectangle for a step with no place on the screen.
const placed = (bounds: Rect) => bounds.width_pt > 0 && bounds.height_pt > 0;
const placeOf = (action: Action) =>
  'target' in action && placed(action.target.bounds) ? action.target.bounds : null;

const words = (action: Action) =>
  stepText(action)
    .map((part) => (typeof part === 'string' ? part : part.text))
    .join('');

/**
 * What this overlay heard of the key. `past` is the run the key last went down over: that run's cursor
 * never shows again. `here` says the island is on this display; `null` until a key is heard, when the
 * main display counts.
 */
export type Key = {
  readonly down: boolean;
  readonly past: RunId | null;
  readonly here: boolean | null;
};

export const unheard: Key = { down: false, past: null, here: null };

/** The key went down or up. A press while a card asks belongs to the card, so it clears nothing. */
export function keyed(key: Key, run: RunState, state: 'pressed' | 'released', here: boolean): Key {
  if (state === 'released') return { ...key, down: false, here };
  return asking(run) === null ? { down: true, past: run.run, here } : key;
}

// Just under the island, which sits at the top middle of its display.
const RESTING_Y = 64;
const island = (display: Rect, key: Key) => key.here ?? (display.x_pt === 0 && display.y_pt === 0);

type Pointing = {
  /** `null`: no place yet, so it rests under the island. */
  readonly bounds: Rect | null;
  readonly lit: boolean;
  readonly pressed: boolean;
  readonly tag?: string;
  /** It waits for the person: a card asks, or the run is paused. */
  readonly paused?: boolean;
};

// The target of the card that asks, else of the newest step that has one, else under the island. A
// step with no place keeps it where it is and lights it with its words; it never pretends to be there.
function pointing(run: RunState): Pointing {
  const asked = run.approvals[0]?.act;
  if (asked !== undefined && 'place' in asked && placed(asked.place.target.bounds))
    return { bounds: asked.place.target.bounds, lit: false, pressed: false, paused: true };
  const step = run.steps.findLast((known) => placeOf(known.action) !== null);
  const bounds = step === undefined ? null : placeOf(step.action);
  const newest = run.steps.at(-1);
  if (newest === undefined) return { bounds, lit: false, pressed: false };
  // The press shows when the cursor arrives, even once the engine has pressed or the run has ended.
  const pressed =
    newest === step &&
    newest.action.kind === 'click' &&
    run.pause === null &&
    run.question === null;
  if (run.ending !== null) return { bounds, lit: false, pressed };
  if (run.pause !== null || run.question !== null)
    return { bounds, lit: false, pressed: false, paused: true };
  const tag = run.waiting === null ? words(newest.action) : 'Waiting for an answer';
  return { bounds, lit: true, pressed, tag };
}

const middleOn = (bounds: Rect, display: Rect): Point | null => {
  const x = bounds.x_pt + bounds.width_pt / 2;
  const y = bounds.y_pt + bounds.height_pt / 2;
  const on = meets({ x_pt: x, y_pt: y, width_pt: 1, height_pt: 1 }, display);
  return on ? { x_pt: x - display.x_pt, y_pt: y - display.y_pt } : null;
};

// The middle of what it acts on, in the points of the display that holds it, and only there; with no
// place, under the island, on the island's display only.
function cursorOn(display: Rect, run: RunState, key: Key): CursorMark | null {
  if (key.down || run.run === null || run.run === key.past) return null;
  const here = island(display, key);
  const rest = { x_pt: display.width_pt / 2, y_pt: RESTING_Y };
  const at = pointing(run);
  const resting = here ? rest : null;
  const point = at.bounds === null ? resting : middleOn(at.bounds, display);
  if (point === null) return null;
  // shortcut: another display than the island's starts it from its own top middle; pass the island's place if that looks wrong.
  const from = here ? rest : { x_pt: display.width_pt / 2, y_pt: 16 };
  const { lit, pressed } = at;
  const tag = at.tag === undefined ? {} : { tag: at.tag };
  const ending = run.ending === null ? {} : { ending: true };
  const paused = at.paused === true ? { paused: true } : {};
  return { at: point, from, pressed, lit, ...tag, ...paused, ...ending };
}

/**
 * What one display draws, in its own points: a ring around what an approval asks to press, and
 * around what the working step is about to press, and dove's own cursor: under the island while
 * it waits, where the engine acts, and where it last went for a moment after the run.
 * It is drawn only; the person's pointer never moves.
 */
export function overlayView(run: RunState, display: Rect, key: Key = unheard): OverlayView {
  const cursor = cursorOn(display, run, key);
  const shown = cursor === null ? {} : { cursor };
  if (run.ending !== null) return { ...shown, marks: [] };
  if (run.pause?.kind === 'person_took_over') return { ...shown, marks: [], taken: true };
  const asked = run.mark?.kind === 'highlight' ? ringOn(display, 'highlight', run.mark.bounds) : [];
  const step = run.steps.at(-1);
  const pressing =
    step?.status === 'working' && step.action.kind === 'click'
      ? ringOn(display, 'target', step.action.target.bounds)
      : [];
  return { ...shown, marks: [...asked, ...pressing] };
}
