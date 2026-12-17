import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, test, vi } from 'vitest';
import { Island, type Answer, type IslandAct, type IslandView, type Line } from '#ui/island';
import { LINES } from '#ui/island/island.stories';

const plain = (line: Line) =>
  line.text.map((part) => (typeof part === 'string' ? part : part.text)).join('');

// Kept outside the tests, so each test reads straight.
const expected = (line: Line) => ({
  words: [line.word, plain(line), line.value ?? '', line.hint ?? ''],
  buttons: line.action ? [line.action.label] : [],
});

const show = (view: IslandView, onAct = vi.fn<(act: IslandAct) => void>()) =>
  render(
    <Island
      placement="notch"
      notch_pt={220}
      view={view}
      onAct={onAct}
      onAnswer={vi.fn<(card: string, answer: Answer) => void>()}
      onWords={vi.fn<(words: string) => void>()}
      onStart={vi.fn<() => void>()}
    />,
  );

describe('every line of the canvas', () => {
  test('there are 28, and typing is a view of its own', () => {
    expect(Object.keys(LINES)).toHaveLength(28);
  });

  test.each(Object.entries(LINES))('%s shows its word, its text and its action', (_, line) => {
    const onAct = vi.fn<(act: IslandAct) => void>();
    const { container } = show({ kind: 'line', line }, onAct);
    const drawn = container.querySelector('[data-part="line"]')?.textContent;
    const want = expected(line);
    for (const word of want.words) expect(drawn).toContain(word);
    const buttons = screen.queryAllByRole('button').filter((b) => b.textContent !== 'Stop');
    expect(buttons.map((b) => b.textContent)).toEqual(want.buttons);
  });
});

describe('text', () => {
  test('quiet words are grey and struck words are struck through', () => {
    const line = LINES.corrected;
    const { container } = show({
      kind: 'line',
      line: { ...line, text: ['See ', { text: 'you', as: 'quiet' }, { text: '10', as: 'struck' }] },
    });
    expect(container.querySelector('.q')?.textContent).toBe('you');
    expect(container.querySelector('s')?.textContent).toBe('10');
  });
});

describe('actions', () => {
  test('an action is ignored for 400 ms after it appears, then acts once', () => {
    vi.useFakeTimers();
    const onAct = vi.fn<(act: IslandAct) => void>();
    show({ kind: 'line', line: LINES.paused }, onAct);
    const carry = screen.getByRole('button', { name: 'Carry on' });
    vi.advanceTimersByTime(399);
    fireEvent.click(carry);
    expect(onAct).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    fireEvent.click(carry);
    expect(onAct.mock.calls).toEqual([['carry_on']]);
    vi.useRealTimers();
  });
});

describe('voice', () => {
  test('while words are heard, a long sentence keeps its end in view and its start fades', () => {
    const long = [
      'Tell Priya I’m still coming and that I will bring the map, the spare key and the long list for the shop',
    ];
    const { container, rerender } = show({
      kind: 'line',
      line: { ...LINES.listening, text: long },
    });
    const say = container.querySelector('.rw .say');
    expect(say?.getAttribute('dir')).toBe('rtl');
    expect(say?.firstElementChild?.getAttribute('dir')).toBe('ltr');
    expect(say?.textContent).toBe(long[0]);
    rerender(
      <Island
        placement="notch"
        notch_pt={220}
        view={{ kind: 'line', line: { ...LINES.longwork, text: long } }}
        onAct={vi.fn<(act: IslandAct) => void>()}
        onAnswer={vi.fn<(card: string, answer: Answer) => void>()}
        onWords={vi.fn<(words: string) => void>()}
        onStart={vi.fn<() => void>()}
      />,
    );
    expect(container.querySelector('.rw .say')?.getAttribute('dir')).toBeNull();
  });

  test('a line with levels draws one bar for each, scaled to the level', () => {
    const { container } = show({ kind: 'line', line: LINES.listening });
    const bars = [...container.querySelectorAll('.lv i')].map((bar) => bar.getAttribute('style'));
    expect(bars).toEqual(LINES.listening.levels.map((v) => `transform: scaleY(${v});`));
  });

  test('a line without levels draws no bars, only its icon, word and words', () => {
    const { container } = show({
      kind: 'line',
      line: {
        ...LINES.working,
        icon: 'microphone',
        word: 'Listening',
        stop: false,
        light: 'full',
        text: ['Tell Priya'],
      },
    });
    expect(container.querySelector('.lv')).toBeNull();
    expect(container.querySelector('[data-part="line"]')?.textContent).toContain('Listening');
  });
});

const typingPart = (root: HTMLElement) => {
  const part = root.querySelector('[data-part="typing"]');
  if (part === null) throw new Error('no typing island');
  return part;
};

describe('typing', () => {
  test('the words go out as they are typed, and Return or the arrow starts', () => {
    const onWords = vi.fn<(words: string) => void>();
    const onStart = vi.fn<() => void>();
    render(
      <Island
        placement="flat"
        notch_pt={0}
        view={{ kind: 'typing', words: 'Tell Priya' }}
        onAct={vi.fn<(act: IslandAct) => void>()}
        onAnswer={vi.fn<(card: string, answer: Answer) => void>()}
        onWords={onWords}
        onStart={onStart}
      />,
    );
    const field = screen.getByRole('textbox', { name: 'Ask dove' });
    expect(field).toHaveProperty('value', 'Tell Priya');
    fireEvent.change(field, { target: { value: 'Tell Priya I' } });
    expect(onWords).toHaveBeenCalledWith('Tell Priya I');
    fireEvent.keyDown(field, { key: 'Enter' });
    fireEvent.click(screen.getByRole('button', { name: 'Start' }));
    expect(onStart).toHaveBeenCalledTimes(2);
  });

  test('Option+Space never lands in the field', () => {
    show({ kind: 'typing', words: 'open' });
    const field = screen.getByRole('textbox', { name: 'Ask dove' });
    expect(fireEvent.keyDown(field, { key: '\u00a0', code: 'Space', altKey: true })).toBe(false);
    expect(fireEvent.keyDown(field, { key: ' ', code: 'Space' })).toBe(true);
  });

  test('a press on the island keeps the caret in the field', () => {
    const { container } = show({ kind: 'typing', words: 'open' });
    const field = screen.getByRole('textbox', { name: 'Ask dove' });
    expect(fireEvent.pointerDown(typingPart(container))).toBe(false);
    expect(fireEvent.pointerDown(field)).toBe(true);
  });
});

// While it works or waits for the model, a band of light crosses its word; never otherwise.
const SHEEN: readonly (readonly [keyof typeof LINES, number])[] = [
  ['working', 1],
  ['slow', 1],
  ['listening', 0],
  ['unclear', 0],
  ['paused', 0],
  ['error', 0],
];

// The island says its tone, so a failure can shake it once.
const TONED: readonly (readonly [keyof typeof LINES, string])[] = [
  ['error', 'bad'],
  ['working', 'agent'],
  ['paused', 'rest'],
  ['done', 'done'],
];

describe('motion', () => {
  test.each(SHEEN)('%s draws %i sheen on its word', (name, count) => {
    const { container } = show({ kind: 'line', line: LINES[name] });
    expect(container.querySelectorAll('.k b.sheen')).toHaveLength(count);
  });

  test.each(TONED)('%s marks the island %s', (name, tone) => {
    const { container } = show({ kind: 'line', line: LINES[name] });
    expect(container.querySelector('.od-island')?.getAttribute('data-tone')).toBe(tone);
  });
});
