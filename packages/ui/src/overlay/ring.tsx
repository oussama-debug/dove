import { useId } from 'react';
import type { Point, Rect } from '@dove/contract';
import type { RingKind } from './view';

// Set outside the thing, and its corner, as the canvas draws each kind.
const SHAPE = {
  reading: { pad: 2, r: 13, tone: 'agent' },
  target: { pad: 1, r: 10, tone: 'agent' },
  was_here: { pad: 1, r: 10, tone: 'rest' },
  highlight: { pad: 0, r: 8, tone: 'agent' },
  drop_here: { pad: 0, r: 6, tone: 'agent' },
} satisfies Record<RingKind, { pad: number; r: number; tone: 'agent' | 'rest' }>;

/** A line round the thing it reads, will press, pressed before, shows you, or wants you to drop on. */
export function Ring({ ring, bounds }: { readonly ring: RingKind; readonly bounds: Rect }) {
  const { pad, r, tone } = SHAPE[ring];
  const box = {
    left: bounds.x_pt - pad,
    top: bounds.y_pt - pad,
    width: bounds.width_pt + pad * 2,
    height: bounds.height_pt + pad * 2,
    borderRadius: r,
  };
  return (
    <>
      {ring === 'highlight' && <div className="mk agent" style={box} />}
      <div className={`rg ${ring} ${tone}`} style={box} />
    </>
  );
}

// Clear where the line starts, full at its tip.
function Fade(props: {
  readonly id: string;
  readonly from: Point;
  readonly to: Point;
  readonly color: string;
  readonly opacity: number;
}) {
  const { from, to } = props;
  return (
    <linearGradient
      id={props.id}
      gradientUnits="userSpaceOnUse"
      x1={from.x_pt}
      y1={from.y_pt}
      x2={to.x_pt}
      y2={to.y_pt}
    >
      <stop offset="0" stopColor={props.color} stopOpacity="0" />
      <stop offset="1" stopColor={props.color} stopOpacity={props.opacity} />
    </linearGradient>
  );
}

// A gentle elbow from where the thing is to where it goes, with its head along the last stretch.
function paths(from: Point, to: Point) {
  const bend = { x: from.x_pt, y: to.y_pt };
  // The last stretch runs from the bend, or from the start when the two are one above the other.
  const last = to.x_pt === from.x_pt ? { x: from.x_pt, y: from.y_pt } : bend;
  const angle = Math.atan2(to.y_pt - last.y, to.x_pt - last.x);
  const wing = (side: number) => {
    const a = angle + side * 2.43;
    return `${to.x_pt + 9.2 * Math.cos(a)} ${to.y_pt + 9.2 * Math.sin(a)}`;
  };
  return {
    line: `M${from.x_pt} ${from.y_pt} Q${bend.x} ${bend.y} ${to.x_pt} ${to.y_pt}`,
    head: `M${wing(-1)} L${to.x_pt} ${to.y_pt} L${wing(1)}`,
  };
}

// It draws on over a dark edge, so it reads on any background; its head comes last.
export function Arrow({
  from,
  to,
  width,
  height,
}: {
  readonly from: Point;
  readonly to: Point;
  readonly width: number;
  readonly height: number;
}) {
  const id = useId();
  const { line, head } = paths(from, to);
  const ends = { from, to };
  return (
    <svg
      className="arrow agent"
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      aria-hidden
    >
      <defs>
        <Fade id={`${id}l`} {...ends} color="var(--a)" opacity={1} />
        <Fade id={`${id}e`} {...ends} color="var(--edge)" opacity={1} />
      </defs>
      <path className="draw edge" d={line} stroke={`url(#${id}e)`} pathLength={1} />
      <path className="draw" d={line} stroke={`url(#${id}l)`} pathLength={1} />
      <g className="head">
        <path className="edge" d={head} stroke="var(--edge)" />
        <path d={head} stroke="var(--a)" />
      </g>
    </svg>
  );
}
