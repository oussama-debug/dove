import type { Point, Rect } from '@dove/contract';

/** Where dove's cursor is. Lit while it works; it stays dark while it waits or hands over. */
export type CursorMark = {
  readonly at: Point;
  /** Where it was before it first shows, so it comes from there. */
  readonly from?: Point;
  /** The press shows once it arrives, even if the act is already over. */
  readonly pressed: boolean;
  readonly lit: boolean;
  readonly tag?: string;
  /** The run waits for the person: a pause mark beside it says it is still on purpose. */
  readonly paused?: boolean;
  /** The run is over: it stays dark for `LINGER_MS` after it arrives, then fades. Gone sooner, it goes at once. */
  readonly ending?: boolean;
};

export const LINGER_MS = 900;

export type RingKind = 'reading' | 'target' | 'was_here' | 'highlight' | 'drop_here';

/** One thing drawn on the screen. A view holds a list, so several can show at once. */
export type Mark =
  | { readonly kind: 'ring'; readonly ring: RingKind; readonly bounds: Rect }
  | { readonly kind: 'note'; readonly beside: Rect; readonly text: string; readonly quiet?: string }
  | { readonly kind: 'arrow'; readonly from: Point; readonly to: Point };

export type OverlayView = {
  readonly cursor?: CursorMark;
  readonly marks: readonly Mark[];
  /** The person moved the mouse or pressed a key: every mark and glow goes, and the cursor stops where it is. */
  readonly taken?: boolean;
};

/**
 * The cursor flies to its target in an upward arc: it rises 22% of the distance, at most 110 points,
 * and takes 0.15 s plus 0.25 ms for each point, never more than 0.4 s.
 */
// The engine acts at once and never waits for the cursor; flights stay short so the mark keeps up with the act.
export const flight = (from: Point, to: Point) => {
  const distance = Math.hypot(to.x_pt - from.x_pt, to.y_pt - from.y_pt);
  return {
    lift: Math.min(distance * 0.22, 110),
    ms: Math.min(400, Math.round(150 + distance / 4)),
  };
};

const eased = (t: number) => (t < 0.5 ? 4 * t ** 3 : 1 - (2 - 2 * t) ** 3 / 2);

/** Where the cursor is at `t` of its flight, 0 to 1: eased along the line, raised by a curve that peaks midway. */
export function along(from: Point, to: Point, t: number): Point {
  const way = eased(t);
  const { lift } = flight(from, to);
  return {
    x_pt: from.x_pt + (to.x_pt - from.x_pt) * way,
    y_pt: from.y_pt + (to.y_pt - from.y_pt) * way - 4 * lift * way * (1 - way),
  };
}
