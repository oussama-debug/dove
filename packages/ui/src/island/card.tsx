import {
  useEffect,
  useRef,
  useState,
  type FocusEvent,
  type HTMLAttributes,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from 'react';
import { Icon } from '#ui/kit';
import { Choices, pickKey } from './choices';
import { Exact, isLong } from './exact';
import { useHold, type HoldHandlers } from './hold';
import { useSettled, Words } from './line';
import type { Answer, Card } from './view';

type Hold = Extract<Card['answers'], { kind: 'hold' }>;
type Props = {
  readonly card: Card;
  readonly answering: boolean;
  readonly answer: (answer: Answer) => void;
};
type View = {
  readonly card: Card;
  readonly answering: boolean;
  readonly onAnswer: (card: string, answer: Answer) => void;
};

type FrameProps = Pick<HTMLAttributes<HTMLDivElement>, 'onKeyDown' | 'onKeyUp' | 'onBlur'> & {
  readonly answering: boolean;
  readonly children: ReactNode;
};

// Given the keyboard, the card takes it itself: no button is chosen, so a stray Return does nothing.
function Frame({ answering, children, ...on }: FrameProps) {
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (answering) card.current?.focus();
  }, [answering]);
  return (
    <div className="card" tabIndex={-1} ref={card} {...on}>
      {children}
    </div>
  );
}

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;

// The time left as a ring that empties from the top, clockwise. Its colour is the number's.
function Dial({ left, total }: { readonly left: number; readonly total: number }) {
  const gone = total > 0 ? Math.min(1, Math.max(0, (total - left) / total)) : 1;
  return (
    <svg className="dial" width={14} height={14} viewBox="0 0 14 14" aria-hidden="true">
      <circle className="all" cx={7} cy={7} r={5.5} />
      <circle className="left" cx={7} cy={7} r={5.5} pathLength={1} strokeDashoffset={gone} />
    </svg>
  );
}

function Head({ card, hint }: { readonly card: Card; readonly hint: boolean }) {
  return (
    <>
      <div className={card.stop ? 'hd run' : 'hd'}>
        <span className="k">
          <Icon name={card.icon} size={16} />
          <b>{card.word}</b>
        </span>
        <span className="vs">
          {card.left_s !== undefined && (
            <span className={card.left_s < 10 ? 'v hot' : 'v'}>
              {card.total_s !== undefined && <Dial left={card.left_s} total={card.total_s} />}
              {clock(card.left_s)}
            </span>
          )}
        </span>
      </div>
      <div className={hint ? 'ask sp' : 'ask'}>
        <span>
          <Words text={card.title} />
        </span>
        {hint && <span className="kb on0">⌥Space to answer</span>}
      </div>
      {card.near && (
        <div className="why">
          <Words text={card.near} />
        </div>
      )}
    </>
  );
}

// The words on the white button. The act's own verb follows "Hold to" in `yes`.
const labelOf = (a: Hold, s: { seen: boolean; holding: boolean; armed: boolean }) => {
  const act = a.yes.replace(/^Hold to /, '');
  if (!s.seen) return 'Show all of it';
  if (s.holding) return 'Keep holding';
  if (s.armed) return `Press again to ${act}`;
  return a.press_twice ? `Press twice to ${act}` : a.yes;
};

type GoProps = {
  readonly answers: Hold;
  readonly hold: HoldHandlers;
  readonly holds: boolean;
  readonly plain: boolean;
  readonly label: string;
  readonly press: (e: MouseEvent) => void;
};

// The white button. It fills while held; a press without a pointer counts only in twos.
function Go({ answers, hold, holds, plain, label, press }: GoProps) {
  const fill = hold.holding
    ? { transform: 'none', transitionDuration: `${answers.hold_ms}ms` }
    : {};
  const pointer = holds
    ? {
        onPointerDown: hold.onPointerDown,
        onPointerUp: hold.onPointerUp,
        onPointerLeave: hold.onPointerLeave,
        onPointerCancel: hold.onPointerCancel,
      }
    : {};
  return (
    <button type="button" className="b go" data-holding={hold.holding} onClick={press} {...pointer}>
      <i className="fill" aria-hidden="true" style={fill} />
      <span>{label}</span>
      {!plain && !hold.holding && !hold.nudge && (
        <>
          <span className="kb on0">⌥Space to answer</span>
          <span className="kb on1">⌘ return</span>
        </>
      )}
    </button>
  );
}

function HoldCard({ card, answering, answers, answer }: Props & { readonly answers: Hold }) {
  const long = isLong(card.body);
  const [shown, setShown] = useState(!long);
  const [seen, setSeen] = useState(!long);
  const [armed, setArmed] = useState(false);
  const settled = useSettled();
  const hold = useHold({ id: card.id, ms: answers.hold_ms, onHeld: () => answer({ kind: 'yes' }) });
  const holds = seen && !answers.press_twice;
  const plain = long || answers.press_twice;
  // A press with no pointer and no held key, as a screen reader, voice control or a switch makes: two presses in place of a hold.
  const press = (e: MouseEvent) => {
    if (!shown) setShown(true);
    else if (!seen || (e.detail !== 0 && !answers.press_twice)) return;
    else if (armed) answer({ kind: 'yes' });
    else setArmed(true);
  };
  const keys = (e: KeyboardEvent) => {
    if (e.key !== 'Escape') {
      if (holds) hold.onKeyDown(e);
    } else if (hold.holding) hold.onKeyDown(e);
    else if (armed) setArmed(false);
    else answer({ kind: 'no' });
  };
  const no = () => {
    if (settled()) answer({ kind: 'no' });
  };
  const blur = (e: FocusEvent) => {
    if (!e.currentTarget.contains(e.relatedTarget)) hold.onBlur();
  };
  return (
    <Frame answering={answering} onKeyDown={keys} onKeyUp={hold.onKeyUp} onBlur={blur}>
      <Head card={card} hint={false} />
      {card.body && <Exact body={card.body} shown={shown} onSeen={() => setSeen(true)} />}
      {card.note !== undefined && <div className="why">{card.note}</div>}
      <div className="bts">
        <span className="lite" aria-hidden="true" />
        <button type="button" className="b no" onClick={no}>
          <span>{answers.no}</span>
          <span className="kb on1">esc</span>
        </button>
        <Go
          answers={answers}
          hold={hold}
          holds={holds}
          plain={plain || armed}
          label={labelOf(answers, { seen, holding: hold.holding || hold.nudge, armed })}
          press={press}
        />
      </div>
    </Frame>
  );
}

function PickCard({
  card,
  answering,
  choices,
  answer,
}: Props & { readonly choices: Extract<Card['answers'], { kind: 'pick' }>['choices'] }) {
  const keys = (e: KeyboardEvent) => {
    const index = pickKey(e.key, choices.length);
    if (index !== undefined) answer({ kind: 'pick', index });
  };
  return (
    <Frame answering={answering} onKeyDown={keys}>
      <Head card={card} hint={choices.some((c) => c.detail !== undefined)} />
      {card.note !== undefined && <div className="why">{card.note}</div>}
      <Choices choices={choices} answer={answer} />
    </Frame>
  );
}

/** The approval card: the open island, grown. It says exactly what you allow, and asks for a hold. */
export function CardView({ card, answering, onAnswer }: View) {
  const a = card.answers;
  const answer = (it: Answer) => onAnswer(card.id, it);
  switch (a.kind) {
    case 'hold':
      return <HoldCard card={card} answering={answering} answers={a} answer={answer} />;
    case 'pick':
      return <PickCard card={card} answering={answering} choices={a.choices} answer={answer} />;
    default:
      a satisfies never;
      throw new Error('unreachable');
  }
}
