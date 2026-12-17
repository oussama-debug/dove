import { useLayoutEffect, useRef, useState } from 'react';
import type { Card } from './view';

type Part = { readonly text: string; readonly as: 'plain' | 'strong' | 'code' };

const SITE = /[a-z][a-z0-9+.-]*:\/\/([^/?#\s:@]+)/gi;
const PROGRAM = /(?:^|\|\|?|&&|;)\s*((?:sudo\s+)?[^\s|;&]+)/g;

const ranges = (text: string, re: RegExp): (readonly [number, number])[] =>
  [...text.matchAll(re)].flatMap((m) => {
    const found = m[1];
    if (found === undefined) return [];
    const at = m.index + m[0].length - found.length;
    return [[at, at + found.length]];
  });

/**
 * The exact text of an address or a command, split so the parts that matter stand out: each site
 * and each program is strong, and a sign you cannot see or a letter from another alphabet is
 * written as its code.
 */
export function visible(text: string): readonly Part[] {
  const address = /^[a-z][a-z0-9+.-]*:\/\//i.test(text);
  const strong = [...ranges(text, SITE), ...(address ? [] : ranges(text, PROGRAM))];
  const parts: Part[] = [];
  let at = 0;
  for (const char of text) {
    const point = char.codePointAt(0) ?? 0;
    const hidden = point < 0x20 || point > 0x7e;
    const as = hidden ? 'code' : strong.some(([a, b]) => at >= a && at < b) ? 'strong' : 'plain';
    const shown = hidden ? `U+${point.toString(16).toUpperCase().padStart(4, '0')}` : char;
    const last = parts.at(-1);
    if (last && last.as === as && as !== 'code')
      parts[parts.length - 1] = { text: last.text + shown, as };
    else parts.push({ text: shown, as });
    at += char.length;
  }
  return parts;
}

/** An address longer than three lines of the card is cut until you ask to see all of it. */
export const isLong = (body: Card['body']) => body?.kind === 'address' && body.text.length > 150;

function Quote({ text }: { readonly text: string }) {
  const box = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState(false);
  const [all, setAll] = useState(false);
  useLayoutEffect(() => {
    const el = box.current;
    if (el && !all) setMore(el.scrollHeight > el.clientHeight + 1);
  }, [text, all]);
  return (
    <>
      <div ref={box} className={all ? 'quo' : 'quo cut'}>
        “{text}
        {all || !more ? '”' : ''}
      </div>
      {more && !all && (
        <button type="button" className="mo" onClick={() => setAll(true)}>
          Show more
        </button>
      )}
    </>
  );
}

type Body = {
  readonly body: NonNullable<Card['body']>;
  readonly shown: boolean;
  readonly onSeen: () => void;
};

/** The exact thing you allow: the message, the address, the command or the keys themselves. */
export function Exact({ body, shown, onSeen }: Body) {
  const box = useRef<HTMLDivElement>(null);
  const cut = isLong(body);
  // The end of an address can carry your data, so it counts as seen only once its last line was on screen.
  const look = () => {
    const el = box.current;
    if (el && shown && el.scrollHeight - el.scrollTop - el.clientHeight <= 1) onSeen();
  };
  useLayoutEffect(look);
  switch (body.kind) {
    case 'quote':
      return <Quote text={body.text} />;
    case 'keys':
      return (
        <div className="keys">
          {body.keys.map((key, i) => (
            <kbd key={i}>{key}</kbd>
          ))}
        </div>
      );
    case 'command':
    case 'address': {
      const kind = body.kind === 'command' ? 'exact cmd' : 'exact';
      return (
        <div ref={box} className={cut ? `${kind} ${shown ? 'all' : 'cut'}` : kind} onScroll={look}>
          {visible(body.text).map((part, i) =>
            part.as === 'plain' ? (
              part.text
            ) : part.as === 'strong' ? (
              <b key={i}>{part.text}</b>
            ) : (
              <span key={i} className="cd">
                {part.text}
              </span>
            ),
          )}
        </div>
      );
    }
    default:
      body satisfies never;
      throw new Error('unreachable');
  }
}
