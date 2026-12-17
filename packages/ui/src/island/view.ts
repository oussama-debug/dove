import type { IconName } from '#ui/kit';

export type Placement = 'notch' | 'flat' | 'full_screen';
export type Tone = 'agent' | 'need' | 'done' | 'bad' | 'rest';
export type Light = 'full' | 'low' | 'thin' | 'off';
export type Text = readonly (string | { readonly text: string; readonly as: 'quiet' | 'struck' })[];
export type IslandAct =
  | 'stop'
  | 'carry_on'
  | 'try_again'
  | 'ask_again'
  | 'fix_words'
  | 'turn_on'
  | 'show'
  | 'open_app';

export type Line = {
  readonly icon: IconName;
  readonly word: string;
  readonly tone: Tone;
  readonly light: Light;
  readonly text: Text;
  readonly value?: string;
  readonly levels?: readonly number[];
  readonly hint?: string;
  /** Its words are still being heard: a long sentence keeps its newest words in view. */
  readonly heard?: boolean;
  readonly action?: { readonly act: IslandAct; readonly label: string };
  readonly stop: boolean;
  readonly folded: boolean;
};

export type Card = {
  readonly id: string;
  readonly icon: IconName;
  readonly word: string;
  readonly title: Text;
  /** Labels read near the target on the screen, under the title. */
  readonly near?: Text;
  readonly stop: boolean;
  readonly left_s?: number;
  /** How long it waits in all: the ring beside `left_s` drains from it. */
  readonly total_s?: number;
  readonly note?: string;
  readonly next?: string;
  readonly body?:
    | { readonly kind: 'quote' | 'command' | 'address'; readonly text: string }
    | { readonly kind: 'keys'; readonly keys: readonly string[] };
  readonly answers:
    | {
        readonly kind: 'hold';
        readonly no: string;
        readonly yes: string;
        readonly hold_ms: 650 | 1500;
        readonly press_twice: boolean;
      }
    | {
        readonly kind: 'pick';
        readonly choices: readonly { readonly title: string; readonly detail?: string }[];
      };
};
export type Answer =
  | { readonly kind: 'yes' }
  | { readonly kind: 'no' }
  | { readonly kind: 'pick'; readonly index: number };

export type IslandView =
  | { readonly kind: 'idle' }
  /** `welcome`: dove has just started, and the glass dove floats beside the island. */
  | { readonly kind: 'hover'; readonly keys: string; readonly welcome: boolean }
  | { readonly kind: 'typing'; readonly words: string }
  | { readonly kind: 'line'; readonly line: Line }
  | { readonly kind: 'card'; readonly card: Card };

/** Width, height, bottom corner, top offset and top corner, in points. Height 0: as tall as its words. */
export type Size = {
  readonly w: number;
  readonly h: number;
  readonly rb: number;
  readonly top: number;
  readonly rt: number;
};
type Form = 'idle' | 'hover' | 'folded' | 'open' | 'card';

const NOTCH: Record<Form, Size> = {
  idle: { w: 220, h: 32, rb: 10, top: 0, rt: 0 },
  hover: { w: 396, h: 37, rb: 13, top: 0, rt: 0 },
  folded: { w: 448, h: 37, rb: 13, top: 0, rt: 0 },
  open: { w: 448, h: 91, rb: 24, top: 0, rt: 0 },
  card: { w: 448, h: 232, rb: 28, top: 0, rt: 0 },
};
const FLAT: Record<Form, Size> = {
  idle: { w: 84, h: 18, rb: 9, top: 3, rt: 9 },
  hover: { w: 196, h: 20, rb: 10, top: 2, rt: 10 },
  folded: { w: 448, h: 28, rb: 14, top: 3, rt: 14 },
  open: { w: 448, h: 72, rb: 22, top: 3, rt: 18 },
  card: { w: 448, h: 232, rb: 28, top: 3, rt: 18 },
};
const PILL: Size = { w: 68, h: 28, rb: 14, top: 3, rt: 14 };

const formOf = (view: IslandView, open: boolean): Form => {
  switch (view.kind) {
    case 'idle':
      return 'idle';
    case 'hover':
      return 'hover';
    case 'typing':
      return 'open';
    case 'line':
      return view.line.folded && !open ? 'folded' : 'open';
    case 'card':
      return 'card';
    default:
      view satisfies never;
      throw new Error('unreachable');
  }
};

const shapeOf = (placement: Placement, notch_pt: number, form: Form) => {
  if (placement === 'notch') return form === 'idle' ? { ...NOTCH.idle, w: notch_pt } : NOTCH[form];
  if (placement === 'full_screen' && form === 'folded') return PILL;
  return FLAT[form];
};

/**
 * The shape for a view. `open` is true while the pointer rests on a folded island. A card is as
 * tall as its words: `card_h` is what they measured, up to 320.
 */
export const sizeOf = (
  placement: Placement,
  notch_pt: number,
  view: IslandView,
  open = false,
  card_h = 0,
): Size => {
  const form = formOf(view, open);
  const size = shapeOf(placement, notch_pt, form);
  return form === 'card' && card_h > 0 ? { ...size, h: Math.min(320, card_h) } : size;
};

/** Every copy of the island is this big, so each smaller size keeps its real corners. */
export const LARGEST_W = 448;
export const LARGEST_H = 360;

declare module 'react' {
  interface CSSProperties {
    [key: `--${string}`]: string;
  }
}
