import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, test, vi } from 'vitest';
import {
  Island,
  sizeOf,
  type Answer,
  type Card,
  type IslandAct,
  type IslandView,
  type Placement,
} from '#ui/island';
import { LINES } from '#ui/island/island.stories';

const idle: IslandView = { kind: 'idle' };
const hover: IslandView = { kind: 'hover', keys: '⌥Space', welcome: false };
const folded: IslandView = { kind: 'line', line: { ...LINES.working, folded: true } };
const open: IslandView = { kind: 'line', line: LINES.working };
const typing: IslandView = { kind: 'typing', words: '' };

// Width, height, bottom corner and top, as the canvas sheet SZ gives them.
const SZ: Record<Placement, readonly (readonly [IslandView, readonly number[]])[]> = {
  notch: [
    [idle, [220, 32, 10, 0]],
    [hover, [396, 37, 13, 0]],
    [folded, [448, 37, 13, 0]],
    [open, [448, 91, 24, 0]],
    [typing, [448, 91, 24, 0]],
  ],
  flat: [
    [idle, [84, 18, 9, 3]],
    [hover, [196, 20, 10, 2]],
    [folded, [448, 28, 14, 3]],
    [open, [448, 72, 22, 3]],
  ],
  full_screen: [
    [idle, [84, 18, 9, 3]],
    [folded, [68, 28, 14, 3]],
    [open, [448, 72, 22, 3]],
  ],
};
const PLACES: readonly Placement[] = ['notch', 'flat', 'full_screen'];
const cases = PLACES.flatMap((placement) =>
  SZ[placement].map(([view, size]) => ({ placement, kind: view.kind, view, size })),
);
const lineOf = (root: HTMLElement) => {
  const line = root.querySelector('[data-part="line"]');
  if (line === null) throw new Error('no line drawn');
  return line;
};
const hasStop = (view: IslandView) => view.kind === 'line' && view.line.stop;

const island = (
  view: IslandView,
  placement: Placement = 'notch',
  onAct = vi.fn<(act: IslandAct) => void>(),
) => (
  <Island
    placement={placement}
    notch_pt={220}
    view={view}
    onAct={onAct}
    onAnswer={vi.fn<(card: string, answer: Answer) => void>()}
    onWords={vi.fn<(words: string) => void>()}
    onStart={vi.fn<() => void>()}
  />
);

describe('size', () => {
  test.each(cases)('$placement $kind is the size the canvas gives', ({ placement, view, size }) => {
    const s = sizeOf(placement, 220, view);
    expect([s.w, s.h, s.rb, s.top]).toEqual(size);
  });

  test('the notch width is read, not assumed', () => {
    expect(sizeOf('notch', 186, idle).w).toBe(186);
  });

  test('the drawn shape follows the size', () => {
    const { container, rerender } = render(island(idle));
    expect(container.querySelector('[data-size]')?.getAttribute('data-size')).toBe('220x32');
    rerender(island(open, 'flat'));
    expect(container.querySelector('[data-size]')?.getAttribute('data-size')).toBe('448x72');
  });

  test('pointing at a folded island opens it downwards, and leaving folds it', () => {
    const { container } = render(island(folded));
    const line = lineOf(container);
    fireEvent.pointerEnter(line);
    expect(container.querySelector('[data-size]')?.getAttribute('data-size')).toBe('448x91');
    fireEvent.pointerLeave(line);
    expect(container.querySelector('[data-size]')?.getAttribute('data-size')).toBe('448x37');
  });
});

describe('Stop', () => {
  const views: readonly IslandView[] = [
    idle,
    hover,
    folded,
    open,
    typing,
    { kind: 'line', line: LINES.done },
    { kind: 'line', line: LINES.paused },
    { kind: 'line', line: LINES.stopped },
  ];

  test('exists exactly when the line has Stop, and is the same node through every change', () => {
    const { rerender } = render(island(idle));
    const seen = [...views, ...views].map((view) => {
      rerender(island(view));
      return screen.queryByRole('button', { name: 'Stop' });
    });
    expect(seen.map((stop) => stop !== null)).toEqual([...views, ...views].map(hasStop));
    expect(new Set(seen.filter((stop) => stop !== null)).size).toBe(1);
  });

  test('acts on the press, once, and from the keyboard', () => {
    const onAct = vi.fn<(act: IslandAct) => void>();
    render(island(open, 'notch', onAct));
    const stop = screen.getByRole('button', { name: 'Stop' });
    fireEvent.pointerDown(stop, { button: 0 });
    fireEvent.click(stop, { detail: 1 });
    fireEvent.click(stop, { detail: 0 });
    fireEvent.pointerDown(stop, { button: 2 });
    expect(onAct.mock.calls).toEqual([['stop'], ['stop']]);
  });
});

describe('status', () => {
  test('is said politely, once for each change', () => {
    const { rerender } = render(island(open));
    const status = screen.getByRole('status');
    expect(status.getAttribute('aria-live')).toBe('polite');
    expect(status.textContent).toBe('Working. Writing your reply to Priya');
    rerender(
      island({ kind: 'line', line: { ...LINES.working, text: ['Checking who it goes to'] } }),
    );
    expect(status.textContent).toBe('Working. Writing your reply to Priya');
    rerender(island({ kind: 'line', line: LINES.corrected }));
    expect(screen.getByRole('status')).toBe(status);
    expect(status.textContent).toBe('Updated. See you at 10:30');
    act(() => rerender(island(idle)));
    expect(status.textContent).toBe('');
  });

  test('an approval or a question is said at once, once, in its own words', () => {
    const asks: Card = {
      id: 'c1',
      icon: 'hold',
      word: 'Needs you',
      stop: true,
      title: ['Send this to Priya'],
      left_s: 40,
      total_s: 60,
      answers: {
        kind: 'hold',
        no: 'Don’t send',
        yes: 'Hold to send',
        hold_ms: 650,
        press_twice: false,
      },
    };
    const which: Card = {
      id: 'q1',
      icon: 'question',
      word: 'Question',
      stop: true,
      title: ['Which Sam?'],
      answers: { kind: 'pick', choices: [{ title: 'Sam Lee' }, { title: 'Sam Ito' }] },
    };
    const { rerender } = render(island(open));
    const alert = screen.getByRole('alert');
    const status = screen.getByRole('status');
    expect(alert.textContent).toBe('');
    rerender(island({ kind: 'card', card: asks }));
    expect([alert.textContent, status.textContent]).toEqual(['Needs you. Send this to Priya', '']);
    rerender(island({ kind: 'card', card: { ...asks, left_s: 39 } }));
    expect(screen.getByRole('alert')).toBe(alert);
    expect(alert.textContent).toBe('Needs you. Send this to Priya');
    rerender(island({ kind: 'card', card: which }));
    expect(alert.textContent).toBe('Question. Which Sam?');
    rerender(island(open));
    expect([alert.textContent, status.textContent]).toEqual([
      '',
      'Working. Writing your reply to Priya',
    ]);
  });
});
