import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { useHold } from '#ui/island';

function Hold({
  id,
  ms,
  onHeld,
}: {
  readonly id: string;
  readonly ms: number;
  readonly onHeld: () => void;
}) {
  const hold = useHold({ id, ms, onHeld });
  return (
    <div onKeyDown={hold.onKeyDown} onKeyUp={hold.onKeyUp} onBlur={hold.onBlur}>
      <button
        type="button"
        data-holding={hold.holding}
        data-nudge={hold.nudge}
        onPointerDown={hold.onPointerDown}
        onPointerUp={hold.onPointerUp}
        onPointerLeave={hold.onPointerLeave}
        onPointerCancel={hold.onPointerCancel}
      >
        Hold to send
      </button>
    </div>
  );
}

const setup = (ms = 650) => {
  const onHeld = vi.fn<() => void>();
  const view = render(<Hold id="a" ms={ms} onHeld={onHeld} />);
  const button = screen.getByRole('button');
  return { onHeld, button, view };
};
const wait = (ms: number) =>
  act(() => {
    vi.advanceTimersByTime(ms);
  });

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('holding', () => {
  test('649 ms is no answer, 650 is one', () => {
    const { onHeld, button } = setup();
    fireEvent.pointerDown(button, { button: 0 });
    wait(649);
    expect(onHeld).not.toHaveBeenCalled();
    wait(1);
    expect(onHeld).toHaveBeenCalledTimes(1);
    wait(5000);
    expect(onHeld).toHaveBeenCalledTimes(1);
  });

  test('1.5 seconds for a hold that deletes or pays', () => {
    const { onHeld, button } = setup(1500);
    fireEvent.pointerDown(button, { button: 0 });
    wait(1499);
    expect(onHeld).not.toHaveBeenCalled();
    wait(1);
    expect(onHeld).toHaveBeenCalledTimes(1);
  });

  test('only the main button holds', () => {
    const { onHeld, button } = setup();
    fireEvent.pointerDown(button, { button: 2 });
    wait(1000);
    expect(onHeld).not.toHaveBeenCalled();
  });

  test.each([
    ['letting go', (b: HTMLElement) => fireEvent.pointerUp(b)],
    ['leaving', (b: HTMLElement) => fireEvent.pointerLeave(b)],
    ['a cancelled pointer', (b: HTMLElement) => fireEvent.pointerCancel(b)],
    ['losing focus', (b: HTMLElement) => fireEvent.blur(b)],
    ['Escape', (b: HTMLElement) => fireEvent.keyDown(b, { key: 'Escape' })],
  ])('%s cancels', (_, end) => {
    const { onHeld, button } = setup();
    fireEvent.pointerDown(button, { button: 0 });
    wait(600);
    end(button);
    wait(1000);
    expect(onHeld).not.toHaveBeenCalled();
    expect(button.dataset['holding']).toBe('false');
  });

  test('a quick click says to keep holding, for a moment', () => {
    const { button } = setup();
    fireEvent.pointerDown(button, { button: 0 });
    wait(100);
    fireEvent.pointerUp(button);
    expect(button.dataset['nudge']).toBe('true');
    wait(1600);
    expect(button.dataset['nudge']).toBe('false');
  });

  test('two quick taps never add up', () => {
    const { onHeld, button } = setup();
    for (const _ of [1, 2, 3]) {
      fireEvent.pointerDown(button, { button: 0 });
      wait(400);
      fireEvent.pointerUp(button);
    }
    wait(1000);
    expect(onHeld).not.toHaveBeenCalled();
  });
});

describe('keys', () => {
  test('Command and Return held works, and key repeat does not count twice', () => {
    const { onHeld, button } = setup();
    fireEvent.keyDown(button, { key: 'Enter', metaKey: true });
    wait(300);
    fireEvent.keyDown(button, { key: 'Enter', metaKey: true, repeat: true });
    wait(350);
    expect(onHeld).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(button, { key: 'Enter', metaKey: true, repeat: true });
    wait(2000);
    expect(onHeld).toHaveBeenCalledTimes(1);
  });

  test('Return alone does not hold, and letting go of Command ends it', () => {
    const { onHeld, button } = setup();
    fireEvent.keyDown(button, { key: 'Enter' });
    wait(1000);
    expect(onHeld).not.toHaveBeenCalled();
    fireEvent.keyDown(button, { key: 'Enter', metaKey: true });
    wait(300);
    fireEvent.keyUp(button, { key: 'Meta' });
    wait(1000);
    expect(onHeld).not.toHaveBeenCalled();
  });
});

describe('one hold, one act', () => {
  test('a press still down when the card changes never answers the new card', () => {
    const { onHeld, button, view } = setup();
    fireEvent.pointerDown(button, { button: 0 });
    wait(400);
    view.rerender(<Hold id="b" ms={650} onHeld={onHeld} />);
    wait(5000);
    expect(onHeld).not.toHaveBeenCalled();
    fireEvent.keyDown(button, { key: 'Enter', metaKey: true, repeat: true });
    wait(5000);
    expect(onHeld).not.toHaveBeenCalled();
  });

  test('after letting go, the new card can be held', () => {
    const { onHeld, button, view } = setup();
    fireEvent.pointerDown(button, { button: 0 });
    view.rerender(<Hold id="b" ms={650} onHeld={onHeld} />);
    fireEvent.pointerDown(button, { button: 0 });
    wait(1000);
    expect(onHeld).not.toHaveBeenCalled();
    fireEvent.pointerUp(button);
    fireEvent.pointerDown(button, { button: 0 });
    wait(650);
    expect(onHeld).toHaveBeenCalledTimes(1);
  });
});
