import { Cursor, fade } from './cursor';
import { Note } from './note';
import { Arrow, Ring } from './ring';
import { useEffect, useState } from 'react';
import type { CursorMark, Mark, OverlayView } from './view';

type Props = { readonly view: OverlayView; readonly width_pt: number; readonly height_pt: number };

function Drawn({
  mark,
  width,
  height,
}: {
  readonly mark: Mark;
  readonly width: number;
  readonly height: number;
}) {
  switch (mark.kind) {
    case 'ring':
      return <Ring ring={mark.ring} bounds={mark.bounds} />;
    case 'note':
      return (
        <Note
          beside={mark.beside}
          text={mark.text}
          quiet={mark.quiet}
          width={width}
          height={height}
        />
      );
    case 'arrow':
      return <Arrow from={mark.from} to={mark.to} width={width} height={height} />;
    default:
      mark satisfies never;
      throw new Error('unreachable');
  }
}

// A cursor that leaves the view stays a moment, fading, then goes; an ended run's cursor, which fades
// by itself, goes at once.
function useLeaving(cursor: CursorMark | undefined) {
  const [last, setLast] = useState(cursor);
  if (cursor !== undefined && cursor !== last) setLast(cursor);
  if (cursor === undefined && last?.ending === true) setLast(undefined);
  const leaving = cursor === undefined && last?.ending !== true ? last : undefined;
  useEffect(() => {
    if (leaving === undefined) return undefined;
    const gone = setTimeout(() => setLast(undefined), 200);
    return () => clearTimeout(gone);
  }, [leaving]);
  return leaving;
}

/** What dove draws over the screen. It never takes a click or the keys; everything in it lets them through. */
export function Overlay({ view, width_pt, height_pt }: Props) {
  const leaving = useLeaving(view.cursor);
  const cursor = view.cursor ?? leaving;
  if (cursor === undefined && view.marks.length === 0) return null;
  const taken = view.taken === true;
  return (
    <div
      className="od-overlay"
      aria-hidden="true"
      inert
      style={{ width: width_pt, height: height_pt, pointerEvents: 'none' }}
    >
      {view.marks.length > 0 && (
        <div className="marks" data-fade style={fade(taken)}>
          {view.marks.map((mark, i) => (
            <Drawn key={`${mark.kind} ${i}`} mark={mark} width={width_pt} height={height_pt} />
          ))}
        </div>
      )}
      {cursor && (
        <Cursor cursor={cursor} taken={taken} width={width_pt} leaving={cursor === leaving} />
      )}
    </div>
  );
}
