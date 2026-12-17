import type { Rect } from '@dove/contract';
import { Overlay } from './overlay';
import type { OverlayView } from './view';

const W = 760;
const H = 470;
const rect = (x_pt: number, y_pt: number, width_pt: number, height_pt: number): Rect => ({
  x_pt,
  y_pt,
  width_pt,
  height_pt,
});
const at = (x_pt: number, y_pt: number) => ({ x_pt, y_pt });

// The canvas desktop: a Chatter window, a Filer window and a Planner week, 760 by 470.
const WINDOW = rect(60, 66, 640, 372);
const ROW = (i: number) => rect(68, 112 + i * 56, 200, 54);
const FIELD = rect(292, 392, 352, 32);
const SLOT = (day: number, from: number, to: number) =>
  rect(60 + 46 + day * 118.8 + 3, 66 + 84 + (from - 9) * 46 + 1, 112.8, (to - from) * 46 - 2);
const FRIDAY = SLOT(4, 10, 11);
const SYNC = SLOT(3, 13, 14);

// Just under the island, in the middle of the top.
const REST = at(W / 2, 64);

/** The boards of the canvas, "On the desktop". */
export const BOARDS = {
  /** The key was let go, or a typed request sent: it waits under the island. */
  resting: { cursor: { at: REST, pressed: false, lit: false }, marks: [] },
  /** A step with no place: it stays where it is, lit, and says what it does. */
  placeless: {
    cursor: { at: REST, pressed: false, lit: true, tag: 'Opening an app' },
    marks: [],
  },
  /** The run is over: it waits where it last went, dark, then fades. */
  ended: { cursor: { at: at(254, 160), pressed: false, lit: false, ending: true }, marks: [] },
  ready: { marks: [{ kind: 'ring', ring: 'reading', bounds: WINDOW }] },
  moving: {
    cursor: { at: at(254, 160), pressed: false, lit: true, tag: 'Finding Priya' },
    marks: [{ kind: 'ring', ring: 'target', bounds: ROW(0) }],
  },
  clicking: {
    cursor: { at: at(254, 160), pressed: true, lit: true, tag: "Opening Priya's chat" },
    marks: [{ kind: 'ring', ring: 'target', bounds: ROW(0) }],
  },
  corrected: {
    cursor: { at: at(544, 414), pressed: false, lit: true, tag: 'Changing 10 to 10:30' },
    marks: [{ kind: 'ring', ring: 'target', bounds: FIELD }],
  },
  retry: {
    cursor: { at: at(254, 216), pressed: false, lit: true, tag: 'Same chat, new place' },
    marks: [
      { kind: 'ring', ring: 'was_here', bounds: ROW(0) },
      { kind: 'ring', ring: 'target', bounds: ROW(1) },
    ],
  },
  slow: {
    cursor: { at: at(412, 222), pressed: false, lit: true, tag: 'Waiting for an answer' },
    marks: [],
  },
  highlighting: {
    marks: [
      { kind: 'ring', ring: 'highlight', bounds: rect(218, 209, 474, 202) },
      { kind: 'note', beside: rect(218, 209, 474, 202), text: '8 of these are older than 30 days' },
    ],
  },
  pointing: {
    marks: [
      { kind: 'ring', ring: 'target', bounds: FRIDAY },
      {
        kind: 'note',
        beside: FRIDAY,
        text: 'Friday at 10 is free',
        quiet: 'Lena and Sam are free too',
      },
    ],
  },
  teaching: {
    marks: [
      { kind: 'ring', ring: 'target', bounds: SYNC },
      { kind: 'ring', ring: 'drop_here', bounds: FRIDAY },
      {
        kind: 'arrow',
        from: at(SYNC.x_pt + 62, SYNC.y_pt - 8),
        to: at(FRIDAY.x_pt - 10, FRIDAY.y_pt + FRIDAY.height_pt / 2),
      },
      {
        kind: 'note',
        beside: SYNC,
        text: 'Your turn. Drag Design sync to Friday at 10',
        quiet: 'It waits for you',
      },
    ],
  },
} satisfies Record<string, OverlayView>;

export default { title: 'Overlay', excludeStories: ['BOARDS'] };

// The board drawn over a plain desktop the size of the canvas tiles.
const show = (view: OverlayView) => ({
  render: () => (
    <div
      style={{
        width: W,
        height: H,
        borderRadius: 12,
        overflow: 'hidden',
        background: 'linear-gradient(160deg, #c9d3e0, #e8ecf2)',
      }}
    >
      <Overlay view={view} width_pt={W} height_pt={H} />
    </div>
  ),
});

export const Resting = show(BOARDS.resting);
export const Placeless = show(BOARDS.placeless);
export const Ended = show(BOARDS.ended);
export const Ready = show(BOARDS.ready);
export const Moving = show(BOARDS.moving);
export const Clicking = show(BOARDS.clicking);
export const Corrected = show(BOARDS.corrected);
export const Retry = show(BOARDS.retry);
export const Slow = show(BOARDS.slow);
export const Highlighting = show(BOARDS.highlighting);
export const Pointing = show(BOARDS.pointing);
export const Teaching = show(BOARDS.teaching);
