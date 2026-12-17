import { render } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import {
  Island,
  sizeOf,
  type Answer,
  type IslandAct,
  type IslandView,
  type Placement,
} from '#ui/island';

const idle: IslandView = { kind: 'idle' };
const hover: IslandView = { kind: 'hover', keys: '⌥Space', welcome: false };

const show = (view: IslandView, placement: Placement) =>
  render(
    <Island
      placement={placement}
      notch_pt={220}
      view={view}
      onAct={vi.fn<(act: IslandAct) => void>()}
      onAnswer={vi.fn<(card: string, answer: Answer) => void>()}
      onWords={vi.fn<() => void>()}
      onStart={vi.fn<() => void>()}
    />,
  ).container;

test('at rest on a notch the shape keeps its faintest light, steady', () => {
  const root = show(idle, 'notch');
  expect(root.querySelector('.hal')?.className).toBe('hal rest thin');
});

test('at rest off a notch there is no light', () => {
  expect(show(idle, 'flat').querySelector('.hal')).toBeNull();
});

test('at rest the shape has a hairline edge in every theme, and loses it once it works', () => {
  expect(show(idle, 'notch').querySelector('.od-island')?.hasAttribute('data-rest')).toBe(true);
  expect(show(hover, 'flat').querySelector('.od-island')?.hasAttribute('data-rest')).toBe(true);
  expect(
    show({ kind: 'typing', words: '' }, 'notch')
      .querySelector('.od-island')
      ?.hasAttribute('data-rest'),
  ).toBe(false);
});

// Growing under the pointer never leaves the pointer outside: the opened shape holds the resting one.
test.each(['notch', 'flat', 'full_screen'] satisfies Placement[])(
  'on %s the opened island covers the resting one',
  (placement) => {
    const rest = sizeOf(placement, 220, idle);
    const open = sizeOf(placement, 220, hover);
    expect(open.w).toBeGreaterThanOrEqual(rest.w);
    expect(open.top).toBeLessThanOrEqual(rest.top);
    expect(open.top + open.h).toBeGreaterThanOrEqual(rest.top + rest.h);
  },
);
