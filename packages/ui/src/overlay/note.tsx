import type { Rect } from '@dove/contract';

const GAP = 14;
const WIDE = 212;
const EDGE = 8;
const TALL = 64;

type Side = 'left' | 'right' | 'above' | 'below';

// Beside the thing on its left; on its right when the left has no room; above or below a thing too wide for both.
const sideOf = (b: Rect, width: number): Side => {
  if (b.x_pt - GAP - WIDE >= EDGE) return 'left';
  if (b.x_pt + b.width_pt + GAP + WIDE <= width - EDGE) return 'right';
  return b.y_pt - GAP - TALL >= EDGE ? 'above' : 'below';
};

type Props = {
  readonly beside: Rect;
  readonly text: string;
  readonly quiet?: string | undefined;
  readonly width: number;
  readonly height: number;
};

/** A note that points at a thing on the screen, from the side that has room. */
export function Note({ beside: b, text, quiet, width, height }: Props) {
  const side = sideOf(b, width);
  const top = Math.max(EDGE, b.y_pt - 8);
  const tip = b.y_pt + Math.min(15, b.height_pt / 2 - 7);
  const place = {
    left: { right: width - b.x_pt + GAP, top },
    right: { left: b.x_pt + b.width_pt + GAP, top },
    above: { right: Math.max(EDGE, width - b.x_pt - b.width_pt), bottom: height - b.y_pt + GAP },
    below: { right: Math.max(EDGE, width - b.x_pt - b.width_pt), top: b.y_pt + b.height_pt + GAP },
  } satisfies Record<Side, object>;
  const nub = {
    left: { left: b.x_pt - 21, top: tip },
    right: { left: b.x_pt + b.width_pt + 7, top: tip },
  };
  return (
    <>
      {(side === 'left' || side === 'right') && <i className="nub" style={nub[side]} />}
      <div className={`note ${side}`} data-side={side} style={place[side]}>
        <p>{text}</p>
        {quiet !== undefined && <p className="q">{quiet}</p>}
      </div>
    </>
  );
}
