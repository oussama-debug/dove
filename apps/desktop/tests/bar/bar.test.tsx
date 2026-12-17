// @vitest-environment jsdom
import type { RunCommand } from '@dove/contract';
import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import type { Island as Rect, Placed, Pointer, Shortcut } from '#desktop/client/tauri/index.js';
import { Bar } from '#desktop/bar/bar.js';
import { createStore, TAP_MS } from '#desktop/run/store.js';

afterEach(cleanup);

function mount() {
  const sent: RunCommand[] = [];
  const draws: { island: Rect; run: boolean; press_ms: number | null; typing: boolean }[] = [];
  const ears: {
    key?: (shortcut: Shortcut) => void;
    placed?: (placed: Placed) => void;
    pointer?: (pointer: Pointer) => void;
    refuse?: () => void;
  } = {};
  const store = createStore(
    {
      run: async (command) => {
        sent.push(command);
      },
      app: async () => undefined,
      listen: () => () => undefined,
    },
    () => 0,
  );
  const shell = {
    onShortcut: async (hear: (shortcut: Shortcut) => void) => {
      ears.key = hear;
      return () => undefined;
    },
    onPlaced: async (hear: (placed: Placed) => void) => {
      ears.placed = hear;
      return () => undefined;
    },
    onPointer: async (hear: (pointer: Pointer) => void, refuse: () => void) => {
      ears.pointer = hear;
      ears.refuse = refuse;
      return () => undefined;
    },
    drawn: async (island: Rect, run: boolean, press_ms: number | null, typing: boolean) => {
      draws.push({ island, run, press_ms, typing });
    },
  };
  render(<Bar store={store} shell={shell} now={() => 0} />);
  const key = (state: Shortcut['state'], at_ms: number) =>
    act(async () => ears.key?.({ state, at_ms }));
  return { sent, draws, ears, store, key };
}

test('the first draw is said at once, so the shell can register the shortcut', () => {
  const { draws } = mount();
  expect(draws).toHaveLength(1);
  expect(draws[0]?.run).toBe(false);
});

test('a draw is said again only when the island changed', async () => {
  const { draws, ears, key } = mount();
  await act(async () => ears.placed?.({ shape: 'notch', width: 200, gone: false }));
  const placed = draws.length;
  await act(async () => ears.placed?.({ shape: 'notch', width: 200, gone: false }));
  expect(draws).toHaveLength(placed);
  await key('pressed', 1000);
  expect(draws).toHaveLength(placed + 1);
  expect(draws.at(-1)?.island.width).toBe(448);
});

test('the draw that answers a press names that press, so the shell times only that draw', async () => {
  const { draws, key } = mount();
  expect(draws[0]?.press_ms).toBeNull();
  await key('pressed', 1000);
  expect(draws.at(-1)?.press_ms).toBe(1000);
});

test('the shortcut held speaks, and a tap opens typing that Escape closes', async () => {
  const { sent, key } = mount();
  await key('pressed', 1000);
  await key('released', 1000 + TAP_MS - 1);
  expect(sent).toEqual([{ command: 'speak' }, { command: 'end_speech', keep: false }]);
  expect(screen.getByLabelText('Ask dove')).toBeTruthy();
  await act(async () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })));
  expect(screen.queryByLabelText('Ask dove')).toBeNull();
});

test('another app holding the shortcut is said', async () => {
  const { key } = mount();
  await key('taken', 0);
  expect(screen.getByText('Another app uses ⌥Space')).toBeTruthy();
});

test('the shortcut on a waiting card gives the card the keyboard, with no button chosen', async () => {
  const { sent, draws, store, key } = mount();
  await act(async () =>
    store.getState().hear({ from: 'run', event: { event: 'started', run: 'r1' } }),
  );
  await act(async () =>
    store.getState().hear({
      from: 'run',
      event: {
        event: 'approval_needed',
        run: 'r1',
        approval: {
          id: 'a1',
          asked_at_unix_s: 1,
          act: {
            kind: 'send',
            place: {
              app: { id: 'org.example.post', name: 'Post' },
              window: 1,
              target: {
                role: 'button',
                label: 'Send',
                bounds: { x_pt: 0, y_pt: 0, width_pt: 1, height_pt: 1 },
              },
              around: [],
            },
          },
        },
      },
    }),
  );
  expect(draws.at(-1)?.typing).toBe(false);
  expect(document.activeElement?.classList.contains('card')).toBe(false);
  await key('pressed', 1000);
  await key('released', 1010);
  expect(draws.at(-1)?.typing).toBe(true);
  expect(document.activeElement?.classList.contains('card')).toBe(true);
  await act(async () => {
    document.activeElement?.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
    );
  });
  expect(sent).toEqual([{ command: 'deny', approval: 'a1' }]);
});

test('the shell is told when the field opens and the moment it closes, so it moves the keyboard', async () => {
  const { draws, key } = mount();
  await key('pressed', 1000);
  await key('released', 1010);
  expect(draws.at(-1)?.typing).toBe(true);
  await act(async () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })));
  expect(draws.at(-1)?.typing).toBe(false);
});

test('at start the island says what it is for 6 seconds, then rests', async () => {
  let now = 0;
  const store = createStore(
    { run: async () => undefined, app: async () => undefined, listen: () => () => undefined },
    () => now,
  );
  const shell = {
    onShortcut: async () => () => undefined,
    onPlaced: async () => () => undefined,
    onPointer: async () => () => undefined,
    drawn: async () => undefined,
  };
  vi.useFakeTimers();
  render(<Bar store={store} shell={shell} now={() => now} />);
  expect(screen.getByText('⌥Space')).toBeTruthy();
  now = 6000;
  await act(async () => vi.advanceTimersByTime(400));
  vi.useRealTimers();
  expect(screen.queryByText('⌥Space')).toBeNull();
});

test('the shell says when the pointer is on the island, and the resting island opens until it leaves', async () => {
  const { store, ears } = mount();
  await act(async () => store.setState({ bar: { ...store.getState().bar, opened_ms: -10_000 } }));
  expect(screen.queryByText('⌥Space')).toBeNull();
  await act(async () => ears.pointer?.({ over: true }));
  expect(screen.getByText('⌥Space')).toBeTruthy();
  await act(async () => ears.pointer?.({ over: false }));
  expect(screen.queryByText('⌥Space')).toBeNull();
});

test('a message from the shell that is not understood shows as refused', async () => {
  const { ears, store } = mount();
  await act(async () => ears.refuse?.());
  expect(store.getState().bar.refused).toBe(true);
});
