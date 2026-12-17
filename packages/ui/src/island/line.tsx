import { useLayoutEffect, useRef, useState } from 'react';
import { Icon } from '#ui/kit';
import type { IslandAct, Line, Text } from './view';

export function Words({ text }: { readonly text: Text }) {
  return text.map((part, i) =>
    typeof part === 'string' ? (
      part
    ) : part.as === 'struck' ? (
      <s key={i}>{part.text}</s>
    ) : (
      <span key={i} className="q">
        {part.text}
      </span>
    ),
  );
}

/** What a screen reader hears: the word, then the text without its struck parts. */
export const spoken = (word: string, text: Text) =>
  `${word}. ${text.map((p) => (typeof p === 'string' ? p : p.as === 'struck' ? '' : p.text)).join('')}`
    .replace(/\s+/g, ' ')
    .trim();

function Levels({ levels }: { readonly levels: readonly number[] }) {
  return (
    <span className="lv" aria-hidden="true">
      {levels.map((v, i) => (
        <i key={i} style={{ transform: `scaleY(${Math.min(1, Math.max(0.12, v))})` }} />
      ))}
    </span>
  );
}

/** A button that has just appeared ignores presses for 400 ms, so a press meant for what was there before never lands on it. */
export function useSettled() {
  const [born] = useState(() => Date.now());
  return () => Date.now() - born >= 400;
}

function Act({
  act,
  label,
  onAct,
}: {
  readonly act: IslandAct;
  readonly label: string;
  readonly onAct: (act: IslandAct) => void;
}) {
  const settled = useSettled();
  const press = () => {
    if (settled()) onAct(act);
  };
  return (
    <button type="button" className="b" onClick={press}>
      {act === 'carry_on' && <Icon name="play" size={14} />}
      {label}
    </button>
  );
}

// While words are heard, the newest stay in view: the sentence runs right to left as a block, so a
// long one loses its start, which fades, never its end.
function Heard({ text }: { readonly text: Text }) {
  const box = useRef<HTMLSpanElement>(null);
  const [over, setOver] = useState(false);
  useLayoutEffect(() => {
    const el = box.current;
    if (el) setOver(el.scrollWidth > el.clientWidth);
  });
  return (
    <span ref={box} className={over ? 'say heard over' : 'say heard'} dir="rtl">
      <span dir="ltr">
        <Words text={text} />
      </span>
    </span>
  );
}

type Props = {
  readonly line: Line;
  readonly short: boolean;
  readonly onAct: (act: IslandAct) => void;
};

/** A line: its icon and word, a value, then the sentence and what you can do. `short`: folded without a notch. */
export function LineView({ line, short, onAct }: Props) {
  const { action, levels, stop } = line;
  // Working, or waiting for the model: a band of light crosses the word.
  const busy = line.tone === 'agent' && line.light === 'thin';
  const button = action && (
    <Act key={`${action.act}${action.label}`} act={action.act} label={action.label} onAct={onAct} />
  );
  return (
    <>
      <div className={stop ? 'hd run' : 'hd'}>
        <span className="k">
          <Icon name={line.icon} size={16} />
          {!short && <b className={busy ? 'sheen' : undefined}>{line.word}</b>}
        </span>
        {short && (
          <span className="say">
            <Words text={line.text} />
          </span>
        )}
        <span className="vs">
          {line.value !== undefined && <span className={levels ? 'k2' : ''}>{line.value}</span>}
          {levels && !stop && <Levels levels={levels} />}
        </span>
      </div>
      <div className="rw">
        {line.heard ? (
          <Heard text={line.text} />
        ) : (
          <span className={stop && action ? 'say fit' : 'say'}>
            <Words text={line.text} />
          </span>
        )}
        {stop && button}
        <span className="act">
          {line.hint !== undefined && <span className="kb">{line.hint}</span>}
          {!stop && button}
          {stop && levels && <Levels levels={levels} />}
        </span>
      </div>
    </>
  );
}

type Typing = {
  readonly words: string;
  readonly onWords: (words: string) => void;
  readonly onStart: () => void;
};

export function TypingView({ words, onWords, onStart }: Typing) {
  return (
    <>
      <div className="hd">
        <span className="k">
          <Icon name="typing" size={16} />
          <b>Ask</b>
        </span>
        <span className="vs">esc</span>
      </div>
      <div className="rw">
        <span className="say">
          <input
            aria-label="Ask dove"
            value={words}
            autoFocus
            onChange={(e) => onWords(e.target.value)}
            onKeyDown={(e) => {
              // Option+Space is the shortcut: it closes the field, it never types a space into it.
              if (e.altKey && e.code === 'Space') e.preventDefault();
              if (e.key === 'Enter') onStart();
            }}
          />
        </span>
        <span className="act">
          <button type="button" className="b rd" aria-label="Start" onClick={onStart}>
            <Icon name="send" size={17} />
          </button>
        </span>
      </div>
    </>
  );
}
