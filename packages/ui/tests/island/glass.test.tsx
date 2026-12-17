import { render } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { Island, sizeOf, type Answer, type IslandAct, type IslandView } from '#ui/island';
import { Glass } from '#ui/island/glass';
import { LINES } from '#ui/island/island.stories';

const welcome: IslandView = { kind: 'hover', keys: '⌥Space', welcome: true };
const pointed: IslandView = { kind: 'hover', keys: '⌥Space', welcome: false };

const island = (view: IslandView) => (
  <Island
    placement="flat"
    notch_pt={0}
    view={view}
    onAct={vi.fn<(act: IslandAct) => void>()}
    onAnswer={vi.fn<(card: string, answer: Answer) => void>()}
    onWords={vi.fn<() => void>()}
    onStart={vi.fn<() => void>()}
  />
);

const shown = (root: HTMLElement) => root.querySelector('.glass')?.hasAttribute('data-shown');

test('at start the glass dove floats under the island', () => {
  const { container } = render(island(welcome));
  const size = sizeOf('flat', 0, welcome);
  const glass = container.querySelector<HTMLElement>('.glass');
  expect(shown(container)).toBe(true);
  expect(glass?.style.top).toBe(`${size.top + size.h + 8}px`);
});

test.each([
  ['pointed at later', pointed],
  ['at rest', { kind: 'idle' } satisfies IslandView],
  ['while it listens', { kind: 'line', line: LINES.listening } satisfies IslandView],
])('%s there is no glass dove', (_, view) => {
  expect(shown(render(island(view)).container)).toBe(false);
});

test('when the start ends the glass dove stays drawn to fade out', () => {
  const { container, rerender } = render(island(welcome));
  rerender(island({ kind: 'idle' }));
  expect(container.querySelector('.glass svg')).not.toBeNull();
  expect(shown(container)).toBe(false);
});

test('the glass dove never widens what the island takes clicks on', () => {
  const size = sizeOf('flat', 0, welcome);
  const { container } = render(island(welcome));
  expect(container.querySelector('[data-size]')?.getAttribute('data-size')).toBe(
    `${size.w}x${size.h}`,
  );
});

test('two glass doves keep their own gradients and filters', () => {
  const { container } = render(
    <>
      <Glass size={64} />
      <Glass size={32} />
    </>,
  );
  const ids = [...container.querySelectorAll('[id]')].map((el) => el.id);
  expect(new Set(ids).size).toBe(ids.length);
  const used = [...container.querySelectorAll('[fill^="url(#"]')].map((el) =>
    el.getAttribute('fill')?.slice(5, -1),
  );
  expect(ids).toEqual(expect.arrayContaining(used));
  expect(container.querySelectorAll('svg')[1]?.getAttribute('width')).toBe('32');
});
