import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { Island, type Answer, type Card, type IslandAct, type IslandView } from '#ui/island';
import { CARDS } from '#ui/island/card.stories';
import { LINES } from '#ui/island/island.stories';

const plain = (text: Card['title']) =>
  text.map((p) => (typeof p === 'string' ? p : p.text)).join('');
const bodyText = (card: Card) =>
  card.body === undefined ? [] : card.body.kind === 'keys' ? card.body.keys : [card.body.text];
const clock = (s: number | undefined) =>
  s === undefined ? [] : [`${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`];
const yesOf = (card: Card) => {
  const a = card.answers;
  if (a.kind === 'pick') return [];
  if (card.body?.kind === 'address' && card.body.text.length > 150) return ['Show all of it'];
  return [a.press_twice ? a.yes.replace(/^Hold to/, 'Press twice to') : a.yes];
};
const wanted = (card: Card) => [
  card.word,
  plain(card.title),
  ...bodyText(card),
  ...(card.note === undefined ? [] : [card.note]),
  ...(card.next === undefined ? [] : [card.next]),
  ...clock(card.left_s),
  ...(card.answers.kind === 'pick'
    ? card.answers.choices.flatMap((c) => [c.title, c.detail ?? ''])
    : [card.answers.no]),
  ...yesOf(card),
];

const fns = () => ({
  onAct: vi.fn<(act: IslandAct) => void>(),
  onAnswer: vi.fn<(card: string, answer: Answer) => void>(),
});
type Fns = ReturnType<typeof fns>;
const island = (view: IslandView, f: Fns) => (
  <Island
    placement="notch"
    notch_pt={220}
    view={view}
    onAct={f.onAct}
    onAnswer={f.onAnswer}
    onWords={vi.fn<(w: string) => void>()}
    onStart={vi.fn<() => void>()}
  />
);
const card = (c: Card, f = fns()) => ({ f, ...render(island({ kind: 'card', card: c }, f)) });
const wait = (ms: number) =>
  act(() => {
    vi.advanceTimersByTime(ms);
  });
const yes = (name: RegExp) => screen.getByRole('button', { name });

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

// The same 500 changes on every run.
const seeded = (start: number, views: readonly IslandView[]) => {
  let seed = start;
  const next = () => {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return seed % views.length;
  };
  const any = (): IslandView => views[next()] ?? { kind: 'idle' };
  return { next, any };
};

describe('every card of the canvas', () => {
  test('there are 20', () => {
    expect(Object.keys(CARDS)).toHaveLength(20);
  });

  test.each(Object.entries(CARDS))('%s says what the canvas says', (_, c) => {
    const { container } = card(c);
    const drawn = container.querySelector('.anchor')?.textContent?.replace(/[“”]/g, '');
    for (const words of wanted(c)) expect(drawn).toContain(words);
  });
});

describe('answers', () => {
  test('holding the white button for 650 ms says yes, once', () => {
    const { f } = card(CARDS.ask);
    fireEvent.pointerDown(yes(/Hold to send/), { button: 0 });
    wait(649);
    expect(f.onAnswer).not.toHaveBeenCalled();
    wait(1);
    expect(f.onAnswer.mock.calls).toEqual([['ask', { kind: 'yes' }]]);
  });

  test('a quick click sends nothing and says to keep holding', () => {
    const { f } = card(CARDS.ask);
    const go = yes(/Hold to send/);
    fireEvent.pointerDown(go, { button: 0 });
    wait(100);
    fireEvent.pointerUp(go);
    fireEvent.click(go, { detail: 1 });
    expect(go.textContent).toContain('Keep holding');
    wait(2000);
    expect(f.onAnswer).not.toHaveBeenCalled();
  });

  test('deleting and paying take 1.5 seconds', () => {
    const { f } = card(CARDS.pay);
    fireEvent.pointerDown(yes(/Hold to pay/), { button: 0 });
    wait(1499);
    expect(f.onAnswer).not.toHaveBeenCalled();
    wait(1);
    expect(f.onAnswer).toHaveBeenCalledWith('pay', { kind: 'yes' });
  });

  test('the safe button says no, and so does Escape', () => {
    const { f } = card(CARDS.ask);
    wait(400);
    fireEvent.click(screen.getByRole('button', { name: /Don’t send/ }));
    fireEvent.keyDown(yes(/Hold to send/), { key: 'Escape' });
    expect(f.onAnswer.mock.calls).toEqual([
      ['ask', { kind: 'no' }],
      ['ask', { kind: 'no' }],
    ]);
  });

  test('given the keyboard, the card takes it with no button chosen, and Command and Return held says yes', () => {
    const f = fns();
    render(
      <Island
        placement="notch"
        notch_pt={220}
        view={{ kind: 'card', card: CARDS.ask }}
        answering
        onAct={f.onAct}
        onAnswer={f.onAnswer}
        onWords={vi.fn<(w: string) => void>()}
        onStart={vi.fn<() => void>()}
      />,
    );
    expect(document.activeElement?.classList.contains('card')).toBe(true);
    const press = (init: KeyboardEventInit) =>
      act(() => {
        document.activeElement?.dispatchEvent(
          new KeyboardEvent('keydown', { ...init, bubbles: true }),
        );
      });
    press({ key: 'Enter' });
    wait(650);
    expect(f.onAnswer).not.toHaveBeenCalled();
    press({ key: 'Enter', metaKey: true });
    wait(650);
    expect(f.onAnswer).toHaveBeenCalledWith('ask', { kind: 'yes' });
  });

  test('not given the keyboard, the card leaves it where it is', () => {
    card(CARDS.ask);
    expect(document.activeElement?.classList.contains('card')).toBe(false);
  });

  test('Command and Return held from the safe button says yes', () => {
    const { f } = card(CARDS.ask);
    const no = screen.getByRole('button', { name: /Don’t send/ });
    fireEvent.keyDown(no, { key: 'Enter', metaKey: true });
    wait(650);
    expect(f.onAnswer).toHaveBeenCalledWith('ask', { kind: 'yes' });
  });

  test('without holding, it takes two presses, and Escape takes the first back', () => {
    const { f } = card(CARDS.voice);
    const go = yes(/Press twice to send/);
    fireEvent.click(go, { detail: 0 });
    expect(go.textContent).toContain('Press again to send');
    fireEvent.keyDown(go, { key: 'Escape' });
    expect(go.textContent).toContain('Press twice to send');
    expect(f.onAnswer).not.toHaveBeenCalled();
    fireEvent.click(go, { detail: 0 });
    fireEvent.click(go, { detail: 0 });
    expect(f.onAnswer.mock.calls).toEqual([['voice', { kind: 'yes' }]]);
  });

  test('a keyboard or screen reader press on a hold button needs a second press too', () => {
    const { f } = card(CARDS.ask);
    const go = yes(/Hold to send/);
    fireEvent.click(go, { detail: 0 });
    expect(f.onAnswer).not.toHaveBeenCalled();
    fireEvent.click(go, { detail: 0 });
    expect(f.onAnswer).toHaveBeenCalledWith('ask', { kind: 'yes' });
  });

  test('a choice is picked by a press or by its number', () => {
    const { f } = card(CARDS.question);
    wait(400);
    fireEvent.click(screen.getByRole('button', { name: /Last wrote in May/ }));
    fireEvent.keyDown(screen.getByRole('button', { name: /Wrote to you today/ }), { key: '1' });
    expect(f.onAnswer.mock.calls).toEqual([
      ['question', { kind: 'pick', index: 1 }],
      ['question', { kind: 'pick', index: 0 }],
    ]);
  });

  test('a choice that just appeared ignores a press for 400 ms', () => {
    const { f } = card(CARDS.unknown);
    fireEvent.click(screen.getByRole('button', { name: 'It was sent' }));
    expect(f.onAnswer).not.toHaveBeenCalled();
  });
});

describe('time', () => {
  test('under 10 seconds the number turns amber', () => {
    const f = fns();
    const { container, rerender } = card({ ...CARDS.ask, left_s: 10 }, f);
    expect(container.querySelector('.v')?.textContent).toBe('0:10');
    expect(container.querySelector('.v.hot')).toBeNull();
    rerender(island({ kind: 'card', card: { ...CARDS.ask, left_s: 9 } }, f));
    expect(container.querySelector('.v.hot')?.textContent).toBe('0:09');
  });

  test('a ring beside the number drains with the time left and turns amber with it', () => {
    const f = fns();
    const { container, rerender } = card({ ...CARDS.ask, left_s: 15, total_s: 60 }, f);
    expect(container.querySelector('.v .dial')?.getAttribute('aria-hidden')).toBe('true');
    expect(container.querySelector('.v .dial .left')?.getAttribute('stroke-dashoffset')).toBe(
      '0.75',
    );
    rerender(island({ kind: 'card', card: { ...CARDS.ask, left_s: 9, total_s: 60 } }, f));
    expect(container.querySelector('.v.hot .dial .left')?.getAttribute('stroke-dashoffset')).toBe(
      '0.85',
    );
  });

  test.each([
    [15, 60, '0.75'],
    [70, 60, '0'],
    [5, 0, '1'],
  ])('with %i s left of %i, the ring has drained to %s', (left, total, offset) => {
    const { container } = card({ ...CARDS.ask, left_s: left, total_s: total }, fns());
    expect(container.querySelector('.dial .left')?.getAttribute('stroke-dashoffset')).toBe(offset);
  });
});

describe('one hold, one act', () => {
  test('a press still down when the next card appears never answers it', () => {
    const { f, rerender } = card(CARDS.ask);
    fireEvent.pointerDown(yes(/Hold to send/), { button: 0 });
    wait(400);
    rerender(island({ kind: 'card', card: CARDS.second }, f));
    wait(5000);
    expect(f.onAnswer).not.toHaveBeenCalled();
  });
});

describe('Stop', () => {
  test('stays the same node from line to card and back', () => {
    const f = fns();
    const { rerender } = render(island({ kind: 'line', line: LINES.working }, f));
    const stop = screen.getByRole('button', { name: 'Stop' });
    rerender(island({ kind: 'card', card: CARDS.ask }, f));
    expect(screen.getByRole('button', { name: 'Stop' })).toBe(stop);
    rerender(island({ kind: 'line', line: LINES.allowed }, f));
    expect(screen.getByRole('button', { name: 'Stop' })).toBe(stop);
  });

  test('pressed after each of 500 random changes of shape, every press is a stop', () => {
    const views: readonly IslandView[] = [
      { kind: 'line', line: LINES.working },
      { kind: 'line', line: { ...LINES.working, folded: true } },
      { kind: 'line', line: LINES.adding },
      { kind: 'line', line: LINES.paused },
      { kind: 'line', line: LINES.expired },
      { kind: 'card', card: CARDS.ask },
      { kind: 'card', card: CARDS.question },
      { kind: 'card', card: CARDS.long },
    ];
    const { next, any } = seeded(7, views);
    const f = fns();
    const { rerender } = render(island({ kind: 'line', line: LINES.working }, f));
    const presses = Array.from({ length: 500 }, () => {
      rerender(island(any(), f));
      wait(next() * 20);
      fireEvent.pointerDown(screen.getByRole('button', { name: 'Stop' }), { button: 0 });
      return 'stop';
    });
    expect(f.onAct.mock.calls.map(([a]) => a)).toEqual(presses);
    expect(f.onAnswer).not.toHaveBeenCalled();
  });
});
