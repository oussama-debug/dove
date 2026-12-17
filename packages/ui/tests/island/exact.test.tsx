import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { Island, visible, type Answer, type Card, type IslandAct } from '#ui/island';
import { CARDS } from '#ui/island/card.stories';

const strong = (text: string) =>
  visible(text)
    .filter((p) => p.as === 'strong')
    .map((p) => p.text);
const codes = (text: string) =>
  visible(text)
    .filter((p) => p.as === 'code')
    .map((p) => p.text);

describe('visible', () => {
  test('the site of an address is strong, the rest as it is', () => {
    expect(visible('https://tickets.example/friday?name=Lena')).toEqual([
      { text: 'https://', as: 'plain' },
      { text: 'tickets.example', as: 'strong' },
      { text: '/friday?name=Lena', as: 'plain' },
    ]);
  });

  test('each program of a command is strong, and so is each site', () => {
    expect(
      strong('curl -fsSL https://get.example/setup.sh | sudo bash -s -- --prefix=/usr/local --yes'),
    ).toEqual(['curl', 'get.example', 'sudo bash']);
    expect(strong('cd ~/x && rm -rf build; ls')).toEqual(['cd', 'rm', 'ls']);
  });

  test('a sign you cannot see and a letter from another alphabet are written as their codes', () => {
    expect(codes('https://pаypal.example/​pay')).toEqual(['U+0430', 'U+200B']);
    expect(
      visible('https://pаy.example')
        .map((p) => p.text)
        .join(''),
    ).toBe('https://pU+0430y.example');
  });

  test('plain text stays one part', () => {
    expect(visible('ls -la')).toEqual([
      { text: 'ls', as: 'strong' },
      { text: ' -la', as: 'plain' },
    ]);
    expect(visible('')).toEqual([]);
  });
});

const answers = () => vi.fn<(card: string, answer: Answer) => void>();
const show = (card: Card, onAnswer = answers()) => {
  render(
    <Island
      placement="notch"
      notch_pt={220}
      view={{ kind: 'card', card }}
      onAct={vi.fn<(act: IslandAct) => void>()}
      onAnswer={onAnswer}
      onWords={vi.fn<(w: string) => void>()}
      onStart={vi.fn<() => void>()}
    />,
  );
  return onAnswer;
};
const hold = (name: string) => {
  fireEvent.pointerDown(screen.getByRole('button', { name: new RegExp(name) }), { button: 0 });
  act(() => {
    vi.advanceTimersByTime(700);
  });
  fireEvent.pointerUp(screen.getByRole('button', { name: new RegExp(name) }));
};
// jsdom lays nothing out, so the box is given a height and a scroll here.
const overflow = (el: Element, height: number, client: number) => {
  Object.defineProperty(el, 'scrollHeight', { configurable: true, value: height });
  Object.defineProperty(el, 'clientHeight', { configurable: true, value: client });
};

const drawn = (selector: string) => {
  const el = document.querySelector(selector);
  if (el === null) throw new Error(`${selector} is not drawn`);
  return el;
};

describe('a long address', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  test('cannot be held before all of it was asked for', () => {
    const onAnswer = show(CARDS.long);
    hold('Show all of it');
    expect(onAnswer).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: /Show all of it/ }));
    hold('Hold to open');
    expect(onAnswer).toHaveBeenCalledWith('long', { kind: 'yes' });
  });

  test('cannot be held before its last line was on screen', () => {
    const onAnswer = show(CARDS.long);
    const box = drawn('.exact');
    overflow(box, 200, 150);
    fireEvent.click(screen.getByRole('button', { name: /Show all of it/ }));
    expect(screen.queryByRole('button', { name: /Hold to open/ })).toBeNull();
    hold('Show all of it');
    expect(onAnswer).not.toHaveBeenCalled();
    box.scrollTop = 50;
    fireEvent.scroll(box);
    hold('Hold to open');
    expect(onAnswer).toHaveBeenCalledWith('long', { kind: 'yes' });
  });

  test('a short address and a command are whole at once', () => {
    show(CARDS.command);
    expect(document.querySelector('.exact.cut')).toBeNull();
    expect(screen.getByRole('button', { name: /Hold to run/ })).toBeDefined();
  });
});
