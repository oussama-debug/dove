import { Halo } from './halo';
import { LARGEST_H, LARGEST_W, type Light, type Size, type Tone } from './view';

type Props = {
  readonly size: Size;
  readonly tone: Tone;
  readonly light: Light;
  readonly notch: boolean;
};

// Where each copy sits. Under the notch the top is the screen edge, so two copies do; a floating
// island has corners at the top too, so its top half and bottom half are copies of their own.
const piecesOf = ({ h, top }: Size, notch: boolean) =>
  notch
    ? [{ box: 0, copy: h - LARGEST_H }]
    : [
        { box: top + h / 2 - 400, copy: 400 - h / 2 },
        { box: top + h / 2, copy: h / 2 - LARGEST_H },
      ];

/** The island's black shape and its light, moved by transforms only, so it keeps its real corners at every size. */
export function Shape({ size, tone, light, notch }: Props) {
  const d = (LARGEST_W - size.w) / 2;
  const radii = { '--rt': `${size.rt}px`, '--rb': `${size.rb}px` };
  const pieces = piecesOf(size, notch).flatMap((p, i) => [
    { key: `l${i}`, side: 'l', dx: d, ...p },
    { key: `r${i}`, side: 'r', dx: -d, ...p },
  ]);
  return (
    <>
      {pieces.map((p) => (
        <div
          key={p.key}
          className={`piece ${p.side}`}
          style={{ transform: `translateY(${p.box}px)` }}
        >
          <div
            className={`cp ${tone}`}
            style={{ ...radii, transform: `translate(${p.dx}px, ${p.copy}px)` }}
          >
            <Halo tone={tone} light={light} />
            <div className="bod" />
          </div>
        </div>
      ))}
      {notch && <div className="sh l" style={{ transform: `translateX(${d}px)` }} />}
      {notch && <div className="sh r" style={{ transform: `translateX(${-d}px)` }} />}
    </>
  );
}
