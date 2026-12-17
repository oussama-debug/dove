import { useCallback, useRef, useState, type CSSProperties } from 'react';
import { CardView } from './card';
import { Icon } from '#ui/kit';
import { Glass } from './glass';
import { LineView, TypingView, spoken } from './line';
import { Shape } from './shape';
import {
  LARGEST_H,
  LARGEST_W,
  sizeOf,
  type Answer,
  type IslandAct,
  type IslandView,
  type Light,
  type Placement,
  type Size,
  type Tone,
} from './view';

type Props = {
  readonly placement: Placement;
  readonly notch_pt: number;
  readonly view: IslandView;
  /** The shortcut gave a waiting card the keyboard. */
  readonly answering?: boolean;
  readonly onAct: (act: IslandAct) => void;
  readonly onAnswer: (card: string, answer: Answer) => void;
  readonly onWords: (words: string) => void;
  readonly onStart: () => void;
};

const lookOf = (
  view: IslandView,
  notch: boolean,
): { tone: Tone; light: Light; stop: boolean; said: string; key: string } => {
  switch (view.kind) {
    case 'idle':
    case 'hover':
      // Under a notch the resting island is the notch itself: its faintest light shows the edge.
      return { tone: 'rest', light: notch ? 'thin' : 'off', stop: false, said: '', key: view.kind };
    case 'typing':
      return { tone: 'agent', light: 'low', stop: false, said: '', key: view.kind };
    case 'line': {
      const { line } = view;
      return {
        ...line,
        said: spoken(line.word, line.text),
        key: `${line.icon} ${line.word} ${line.tone}`,
      };
    }
    case 'card': {
      const { card } = view;
      return {
        tone: 'need',
        light: 'full',
        stop: card.stop,
        said: spoken(card.word, card.near ? [...card.title, ' ', ...card.near] : card.title),
        key: `card ${card.id}`,
      };
    }
    default:
      view satisfies never;
      throw new Error('unreachable');
  }
};

// A card is as tall as its words. Measured when it is drawn, before it is painted, and again when it grows.
function useHeight() {
  const [h, setH] = useState(0);
  const watch = useRef<ResizeObserver | undefined>(undefined);
  const measure = useCallback((el: HTMLElement | null) => {
    watch.current?.disconnect();
    if (!el) return;
    setH(el.offsetHeight);
    if (typeof ResizeObserver === 'undefined') return;
    watch.current = new ResizeObserver(() => setH(el.offsetHeight));
    watch.current.observe(el);
  }, []);
  return { h, measure };
}

// Said once each time the island changes what it is, not each time its words move.
function useSaid(key: string, said: string) {
  const [now, setNow] = useState({ key, said });
  if (now.key !== key) setNow({ key, said });
  return now.key === key ? now.said : said;
}

// Opening takes 300 ms, folding 220.
function useGrowth(h: number) {
  const [now, setNow] = useState({ h, ms: 220 });
  if (now.h !== h) setNow({ h, ms: h > now.h ? 300 : 220 });
  return now.h === h ? now.ms : h > now.h ? 300 : 220;
}

function Stop({
  shown,
  onAct,
}: {
  readonly shown: boolean;
  readonly onAct: (act: IslandAct) => void;
}) {
  return (
    <button
      type="button"
      className="stp"
      hidden={!shown}
      onPointerDown={(e) => {
        if (e.button === 0) onAct('stop');
      }}
      onClick={(e) => {
        if (e.detail === 0) onAct('stop');
      }}
    >
      <Icon name="stop" size={12} />
      Stop
    </button>
  );
}

// A card waits for the person, so it is said at once; everything else waits its turn.
const Said = ({ said, card }: { readonly said: string; readonly card: boolean }) => (
  <>
    <div className="sr" role="status" aria-live="polite">
      {card ? '' : said}
    </div>
    <div className="sr" role="alert" aria-live="assertive">
      {card ? said : ''}
    </div>
  </>
);

const Mark = (props: { readonly className: string; readonly style: CSSProperties }) => (
  <div {...props}>dove</div>
);

// At start the glass dove floats under the island, away from the screen's top edge where the island
// always sits. It stays drawn after, so it fades out.
const Welcome = ({ shown, below }: { readonly shown: boolean; readonly below: number }) => (
  <div className="glass" data-shown={shown ? '' : undefined} style={{ top: below + 8 }}>
    <Glass size={64} />
  </div>
);

type Content = Props & {
  readonly size: Size;
  readonly onFold: (pointing: boolean) => void;
  readonly measure: (el: HTMLElement | null) => void;
};

// A press anywhere on the typing island but the field keeps the caret in the field.
const Typed = (props: {
  readonly className: string;
  readonly style: CSSProperties;
  readonly words: string;
  readonly onWords: (words: string) => void;
  readonly onStart: () => void;
}) => (
  <div
    className={props.className}
    style={props.style}
    data-part="typing"
    onPointerDown={(e) => {
      if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
    }}
  >
    <TypingView words={props.words} onWords={props.onWords} onStart={props.onStart} />
  </div>
);

function Content(props: Content) {
  const { view, placement, size, onAct, onAnswer, onFold } = props;
  const flat = placement !== 'notch';
  const box = { left: (LARGEST_W - size.w) / 2, top: size.top, width: size.w };
  const ct = flat ? 'ct flat' : 'ct';
  switch (view.kind) {
    case 'idle':
      return flat && <Mark className={`${ct} mark`} style={box} />;
    case 'hover':
      return (
        <div className={`${ct} rest`} style={box}>
          <div className="hd hover" style={{ height: size.h }}>
            <b>dove</b>
            <span className="kb">{view.keys}</span>
          </div>
        </div>
      );
    case 'typing':
      return <Typed className={`${ct} agent`} style={box} {...props} words={view.words} />;
    case 'line': {
      const pill = size.w < 100;
      return (
        <div
          className={`${ct} ${view.line.tone}`}
          style={box}
          data-part="line"
          onPointerEnter={() => onFold(true)}
          onPointerLeave={() => onFold(false)}
        >
          {!pill && <LineView line={view.line} short={flat && size.h < 40} onAct={onAct} />}
        </div>
      );
    }
    case 'card':
      return (
        <div className={`${ct} need`} style={box} data-part="card" ref={props.measure}>
          <CardView
            key={view.card.id}
            card={view.card}
            answering={props.answering === true}
            onAnswer={onAnswer}
          />
        </div>
      );
    default:
      view satisfies never;
      throw new Error('unreachable');
  }
}

/** The island. It draws only what its view says, and Stop is one button that never moves or changes. */
export function Island(props: Props) {
  const { placement, notch_pt, view, onAct } = props;
  const notch = placement === 'notch';
  const look = lookOf(view, notch);
  // Pointing opens a folded island until the pointer leaves or the island becomes something else.
  const [pointing, setPointing] = useState({ key: '', on: false });
  const point = (on: boolean) => setPointing({ key: look.key, on });
  const card = useHeight();
  const size = sizeOf(placement, notch_pt, view, pointing.on && pointing.key === look.key, card.h);
  const next = view.kind === 'card' ? view.card.next : undefined;
  const said = useSaid(look.key, look.said);
  const ms = useGrowth(size.h);
  const d = (LARGEST_W - size.w) / 2;
  const y = size.top + size.h - LARGEST_H;
  const right = notch ? 7 : size.w < 100 ? (size.w - 67) / 2 : 2;
  return (
    <div
      className="od-island"
      style={{ '--t': `${ms}ms` }}
      data-tone={look.tone}
      data-rest={view.kind === 'idle' || view.kind === 'hover' ? '' : undefined}
    >
      <div className="anchor" data-size={`${size.w}x${size.h}`}>
        <Shape size={size} tone={look.tone} light={look.light} notch={notch} />
        {next !== undefined && (
          <div className="nx" style={{ top: size.top + size.h + 3 }}>
            {next}
          </div>
        )}
        <div className="clip c1" style={{ transform: `translate(${d}px, ${y}px)` }}>
          <div className="clip c2" style={{ transform: `translate(${-2 * d}px, ${-y}px)` }}>
            <div className="clip" style={{ transform: `translateX(${d}px)` }}>
              <Content {...props} size={size} onFold={point} measure={card.measure} />
            </div>
          </div>
        </div>
        <Welcome shown={view.kind === 'hover' && view.welcome} below={size.top + size.h} />
        <div
          className="slot"
          style={{
            top: size.top + (notch ? 6.5 : 2),
            paddingRight: right,
            transform: `translateX(${-d}px)`,
          }}
        >
          <Stop shown={look.stop} onAct={onAct} />
        </div>
      </div>
      <Said said={said} card={view.kind === 'card'} />
    </div>
  );
}
