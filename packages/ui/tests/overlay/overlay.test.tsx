import { act, render } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, describe, expect, test, vi } from 'vitest';
import { Overlay, type OverlayView } from '#ui/overlay';
import { BOARDS } from '#ui/overlay/overlay.stories';
import { along, flight } from '#ui/overlay/view';

const W = 760;
const H = 470;
const draw = (view: OverlayView, width_pt = W) =>
  render(<Overlay view={view} width_pt={width_pt} height_pt={H} />);
const rect = (x_pt: number, y_pt: number) => ({ x_pt, y_pt, width_pt: 100, height_pt: 40 });
const at = (x_pt: number, y_pt: number) => ({ x_pt, y_pt });
const cursorAt = (x_pt: number, y_pt: number): OverlayView => ({
  cursor: { at: at(x_pt, y_pt), pressed: false, lit: true },
  marks: [],
});
const arriving: OverlayView = {
  cursor: { at: at(400, 300), from: at(380, 16), pressed: false, lit: true },
  marks: [],
};
// A system set to reduce motion.
const still = (query: string) => ({ matches: query.includes('reduce') });
const all = (root: Element, selector: string) => [...root.querySelectorAll<HTMLElement>(selector)];
const one = (root: Element, selector: string) => {
  const el = root.querySelector<HTMLElement>(selector);
  if (el === null) throw new Error(`${selector} is not drawn`);
  return el;
};
const ms = (value: string) => Number.parseFloat(value);
// A flight's first, middle and last places.
const frames = (keyframes: Keyframe[] | PropertyIndexedKeyframes | null | undefined) => {
  const all = Array.isArray(keyframes) ? keyframes.map((frame) => String(frame.transform)) : [];
  return [all.at(0), all.at((all.length - 1) / 2), all.at(-1)];
};
const flown = (calls: Parameters<Element['animate']>[], n: number) => frames(calls.at(n)?.[0]);

afterEach(() => {
  vi.restoreAllMocks();
});

// What each board of the canvas shows, and the words on it.
const DRAWS = {
  resting: [['.cur.rest'], ''],
  placeless: [['.cur.lit', '.tag'], 'Opening an app'],
  ended: [['.cur.rest'], ''],
  ready: [['.rg.reading'], ''],
  moving: [['.cur.lit', '.rg.target', '.tag'], 'Finding Priya'],
  clicking: [['.cur.lit', '.press', '.rg.target'], "Opening Priya's chat"],
  corrected: [['.cur.lit', '.rg.target'], 'Changing 10 to 10:30'],
  retry: [['.rg.was_here', '.rg.target'], 'Same chat, new place'],
  slow: [['.cur.lit', '.tag'], 'Waiting for an answer'],
  highlighting: [['.mk', '.rg.highlight', '.note'], '8 of these are older than 30 days'],
  pointing: [['.rg.target', '.note', '.nub'], 'Friday at 10 is freeLena and Sam are free too'],
  teaching: [
    ['.rg.target', '.rg.drop_here', '.arrow', '.note'],
    'Your turn. Drag Design sync to Friday at 10It waits for you',
  ],
} satisfies Record<keyof typeof BOARDS, readonly [readonly string[], string]>;

const NAMES: readonly (keyof typeof BOARDS)[] = [
  'resting',
  'placeless',
  'ended',
  'ready',
  'moving',
  'clicking',
  'corrected',
  'retry',
  'slow',
  'highlighting',
  'pointing',
  'teaching',
];

// These hand over with a dark cursor and nothing else.
const DARK: readonly string[] = ['resting', 'ended'];
const MARKED = NAMES.filter((name) => !DARK.includes(name));

describe('the overlay', () => {
  test.each(NAMES)('draws the %s board', (name) => {
    const [parts, words] = DRAWS[name];
    const { container } = draw(BOARDS[name]);
    expect(parts.map((part) => all(container, part).length)).toEqual(parts.map(() => 1));
    expect(container.textContent).toBe(words);
  });

  test('draws nothing for an empty view', () => {
    const { container } = draw({ marks: [] });
    expect(container.innerHTML).toBe('');
  });

  test('can take neither focus nor a click', () => {
    for (const name of NAMES) {
      const { container, unmount } = draw(BOARDS[name]);
      const root = one(container, '.od-overlay');
      expect(root.getAttribute('aria-hidden')).toBe('true');
      expect(root.hasAttribute('inert')).toBe(true);
      expect(root.style.pointerEvents).toBe('none');
      expect(all(root, 'button, a, input, textarea, select, [tabindex]')).toHaveLength(0);
      unmount();
    }
  });
});

describe('a note', () => {
  test('sits to the left of the thing, its tip on it', () => {
    const { container } = draw({ marks: [{ kind: 'note', beside: rect(400, 200), text: 'Here' }] });
    expect(one(container, '.note').dataset['side']).toBe('left');
    expect(one(container, '.note').style.right).toBe(`${W - 400 + 14}px`);
    expect(all(container, '.nub')).toHaveLength(1);
  });

  test('flips to the right rather than leave the screen', () => {
    const { container } = draw({ marks: [{ kind: 'note', beside: rect(40, 200), text: 'Here' }] });
    expect(one(container, '.note').dataset['side']).toBe('right');
    expect(one(container, '.note').style.left).toBe(`${40 + 100 + 14}px`);
  });

  test('goes above a thing too wide for either side', () => {
    const wide = { x_pt: 218, y_pt: 209, width_pt: 474, height_pt: 202 };
    const { container } = draw({ marks: [{ kind: 'note', beside: wide, text: 'Here' }] });
    expect(one(container, '.note').dataset['side']).toBe('above');
    expect(all(container, '.nub')).toHaveLength(0);
  });

  test('goes below a wide thing at the top of the screen', () => {
    const top = { x_pt: 20, y_pt: 10, width_pt: 720, height_pt: 40 };
    const { container } = draw({ marks: [{ kind: 'note', beside: top, text: 'Here' }] });
    expect(one(container, '.note').dataset['side']).toBe('below');
  });
});

describe('the cursor', () => {
  const travel = (from: OverlayView, to: OverlayView) => {
    const { container, rerender } = draw(from);
    rerender(<Overlay view={to} width_pt={W} height_pt={H} />);
    return one(container, '.cur');
  };

  test('is where its view says, with no flight the first time', () => {
    const flying = vi.spyOn(Element.prototype, 'animate');
    const { container } = draw(cursorAt(254, 160));
    expect(one(container, '.cur').style.transform).toBe('translate(254px, 160px)');
    expect(flying).not.toHaveBeenCalled();
  });

  test('flies an arc that rises 110 points over 500, in 0.15 s plus 0.25 ms a point', () => {
    const flying = vi.spyOn(Element.prototype, 'animate');
    const cur = travel(cursorAt(0, 0), cursorAt(300, 400));
    expect(cur.style.transform).toBe('translate(300px, 400px)');
    expect(flying).toHaveBeenNthCalledWith(1, expect.anything(), {
      duration: 275,
      easing: 'linear',
    });
    expect(flown(flying.mock.calls, 0)).toEqual([
      'translate(0px, 0px)',
      'translate(150px, 90px)',
      'translate(300px, 400px)',
    ]);
  });

  test('never flies for more than 0.4 s', () => {
    const flying = vi.spyOn(Element.prototype, 'animate');
    travel(cursorAt(0, 0), cursorAt(2000, 0));
    expect(flying).toHaveBeenNthCalledWith(1, expect.anything(), {
      duration: 400,
      easing: 'linear',
    });
  });

  test('the first time, it flies from where it was', () => {
    const flying = vi.spyOn(Element.prototype, 'animate');
    const { container } = draw(arriving);
    expect(one(container, '.cur').style.transform).toBe('translate(400px, 300px)');
    expect(flying).toHaveBeenNthCalledWith(1, expect.anything(), {
      duration: 221,
      easing: 'linear',
    });
    expect(flown(flying.mock.calls, 0).at(0)).toBe('translate(380px, 16px)');
  });

  test('mounted twice, as a strict check does, it still flies its first flight', () => {
    const flying = vi.spyOn(Element.prototype, 'animate');
    render(
      <StrictMode>
        <Overlay view={arriving} width_pt={W} height_pt={H} />
      </StrictMode>,
    );
    expect(flying).toHaveBeenLastCalledWith(expect.anything(), { duration: 221, easing: 'linear' });
    expect(flying).toHaveLastReturnedWith(expect.objectContaining({ playState: 'running' }));
  });

  test('sent on mid-flight, it flies on from where it is', () => {
    vi.useFakeTimers();
    const flying = vi.spyOn(Element.prototype, 'animate');
    const { rerender } = draw(cursorAt(0, 0));
    rerender(<Overlay view={cursorAt(600, 800)} width_pt={W} height_pt={H} />);
    act(() => {
      vi.advanceTimersByTime(200);
    });
    rerender(<Overlay view={cursorAt(600, 0)} width_pt={W} height_pt={H} />);
    expect(flown(flying.mock.calls, 1).at(0)).toBe('translate(300px, 290px)');
    expect(flying).toHaveNthReturnedWith(1, expect.objectContaining({ playState: 'idle' }));
    vi.useRealTimers();
  });

  test('gone mid-flight, its flight is cancelled', () => {
    const flying = vi.spyOn(Element.prototype, 'animate');
    const { unmount } = draw(arriving);
    unmount();
    expect(flying).toHaveNthReturnedWith(1, expect.objectContaining({ playState: 'idle' }));
  });

  test('taken over mid-flight, it stops where it is and never lands', () => {
    vi.useFakeTimers();
    const flying = vi.spyOn(Element.prototype, 'animate');
    const pressing: OverlayView = {
      cursor: { at: at(400, 300), from: at(380, 16), pressed: true, lit: true },
      marks: [],
    };
    const { container, rerender } = draw(pressing);
    rerender(<Overlay view={{ ...pressing, taken: true }} width_pt={W} height_pt={H} />);
    act(() => {
      vi.advanceTimersByTime(2000);
    });
    expect(flying).toHaveNthReturnedWith(1, expect.objectContaining({ playState: 'paused' }));
    expect(all(container, '.press')).toHaveLength(0);
    vi.useRealTimers();
  });

  test('taken over and given back after it landed, it does not fly again', () => {
    vi.useFakeTimers();
    const flying = vi.spyOn(Element.prototype, 'animate');
    const { rerender } = draw(arriving);
    act(() => {
      vi.advanceTimersByTime(221);
    });
    rerender(<Overlay view={{ ...arriving, taken: true }} width_pt={W} height_pt={H} />);
    rerender(<Overlay view={arriving} width_pt={W} height_pt={H} />);
    expect(flying).toHaveBeenCalledOnce();
    expect(flying).toHaveNthReturnedWith(1, expect.objectContaining({ playState: 'finished' }));
    vi.useRealTimers();
  });

  test('with less motion, it shows at the target at once, and fades in at each new place', () => {
    vi.stubGlobal('matchMedia', still);
    const flying = vi.spyOn(Element.prototype, 'animate');
    const { container, rerender } = draw(arriving);
    expect(one(container, '.cur').style.transform).toBe('translate(400px, 300px)');
    const first = one(container, '.at');
    rerender(<Overlay view={cursorAt(200, 200)} width_pt={W} height_pt={H} />);
    expect(one(container, '.at')).not.toBe(first);
    expect(flying).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });

  test('when it leaves the view, it fades, then is gone', () => {
    vi.useFakeTimers();
    const { container, rerender } = draw(cursorAt(100, 100));
    rerender(<Overlay view={{ marks: [] }} width_pt={W} height_pt={H} />);
    const cur = one(container, '.cur');
    expect(cur.style.opacity).toBe('0');
    expect(cur.style.transitionProperty).toBe('opacity');
    expect(ms(cur.style.transitionDuration)).toBeLessThanOrEqual(200);
    act(() => {
      vi.advanceTimersByTime(250);
    });
    expect(container.innerHTML).toBe('');
    vi.useRealTimers();
  });

  test('its tag goes to its left rather than leave the screen', () => {
    const tagged = (x: number) => ({
      cursor: { at: at(x, 300), pressed: false, lit: true, tag: 'Changing 10 to 10:30' },
      marks: [],
    });
    expect(one(draw(tagged(300)).container, '.tag').dataset['side']).toBe('right');
    expect(one(draw(tagged(640)).container, '.tag').dataset['side']).toBe('left');
  });

  test('a press draws its ring once it arrives, and only while pressed', () => {
    vi.useFakeTimers();
    const pressed = travel(cursorAt(10, 10), BOARDS.clicking);
    act(() => {
      vi.advanceTimersByTime(221);
    });
    expect(all(pressed, '.press')).toHaveLength(0);
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(all(pressed, '.press')).toHaveLength(1);
    expect(all(travel(BOARDS.clicking, BOARDS.moving), '.press')).toHaveLength(0);
    vi.useRealTimers();
  });

  // Pressed, then the run ended 20 ms later: the press still shows when it arrives, and the cursor
  // waits there, dark, for 900 ms before it fades.
  const ended = (view: OverlayView): OverlayView => ({
    cursor: { at: at(400, 300), pressed: true, lit: false, ending: true },
    marks: view.marks,
  });
  const pressing: OverlayView = {
    cursor: { at: at(400, 300), from: at(380, 16), pressed: true, lit: true, tag: 'Pressing' },
    marks: [],
  };

  test('a run that ends 20 ms after its only press still shows the press, then waits 900 ms', () => {
    vi.useFakeTimers();
    const { container, rerender } = draw(pressing);
    act(() => {
      vi.advanceTimersByTime(20);
    });
    rerender(<Overlay view={ended(pressing)} width_pt={W} height_pt={H} />);
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(all(container, '.press')).toHaveLength(0);
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(all(container, '.press')).toHaveLength(1);
    expect(container.textContent).toBe('');
    act(() => {
      vi.advanceTimersByTime(899);
    });
    expect(one(container, '.cur').style.opacity).toBe('');
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(one(container, '.cur').style.opacity).toBe('0');
    vi.useRealTimers();
  });

  test('a new press while an ended run waits clears it at once', () => {
    vi.useFakeTimers();
    const { container, rerender } = draw(ended(pressing));
    act(() => {
      vi.advanceTimersByTime(300);
    });
    rerender(<Overlay view={{ marks: [] }} width_pt={W} height_pt={H} />);
    expect(container.innerHTML).toBe('');
    vi.useRealTimers();
  });
});

describe('a flight', () => {
  test('lifts 22% of a short distance, and never more than 110 points', () => {
    expect(flight(at(0, 0), at(30, 40)).lift).toBeCloseTo(11);
    expect(flight(at(0, 0), at(300, 400)).lift).toBe(110);
  });

  test('takes 0.15 s, plus 0.25 ms a point, up to 0.4 s', () => {
    expect(flight(at(10, 10), at(10, 10)).ms).toBe(150);
    expect(flight(at(0, 0), at(30, 40)).ms).toBe(163);
    expect(flight(at(0, 0), at(300, 400)).ms).toBe(275);
    expect(flight(at(0, 0), at(1000, 0)).ms).toBe(400);
    expect(flight(at(0, 0), at(4000, 3000)).ms).toBe(400);
  });

  test('starts and ends on its points, and its middle is its lift above the line', () => {
    const [from, to] = [at(100, 500), at(500, 200)];
    expect(along(from, to, 0)).toEqual(from);
    expect(along(from, to, 1)).toEqual(to);
    expect(along(from, to, 0.5)).toEqual(at(300, 350 - 110));
  });

  test('eases in and out: a quarter of the time goes a sixteenth of the way', () => {
    expect(along(at(0, 0), at(800, 0), 0.25)).toEqual(at(50, -25.78125));
    expect(along(at(0, 0), at(800, 0), 0.75)).toEqual(at(750, -25.78125));
  });
});

describe('an arrow', () => {
  test('draws on as one line over a dark edge, with no glow, its head on top', () => {
    const { container } = draw({
      marks: [{ kind: 'arrow', from: at(100, 100), to: at(300, 200) }],
    });
    expect(all(container, '.arrow .draw').map((p) => p.getAttribute('pathLength'))).toEqual([
      '1',
      '1',
    ]);
    expect(all(container, '.arrow .glow, .arrow filter')).toHaveLength(0);
    expect(all(container, '.arrow .edge')).toHaveLength(2);
    expect(all(container, '.arrow .head path')).toHaveLength(2);
  });
});

describe('a waiting cursor', () => {
  test('shows a pause mark beside it while the run waits, and only then', () => {
    const waiting: OverlayView = {
      cursor: { at: at(400, 300), pressed: false, lit: false, paused: true },
      marks: [],
    };
    const { container, rerender } = draw(waiting);
    expect(all(container, '.cur .wait[data-fade] svg')).toHaveLength(1);
    rerender(<Overlay view={cursorAt(400, 300)} width_pt={W} height_pt={H} />);
    expect(all(container, '.cur .wait')).toHaveLength(0);
  });
});

describe('taking over', () => {
  test('every mark and glow is gone within 90 ms, and the cursor stops where it is', () => {
    for (const name of MARKED) {
      const { container, rerender } = draw(BOARDS[name]);
      rerender(<Overlay view={{ ...BOARDS[name], taken: true }} width_pt={W} height_pt={H} />);
      const fading = all(container, '[data-fade]');
      expect(fading.length).toBeGreaterThan(0);
      for (const el of fading) {
        expect(el.style.opacity).toBe('0');
        expect(el.style.transitionProperty).toBe('opacity');
        expect(ms(el.style.transitionDuration)).toBeLessThanOrEqual(90);
        expect(el.style.transitionDelay).toBe('');
      }
    }
  });

  test('every mark that draws is one that fades', () => {
    const { container } = draw(BOARDS.teaching);
    const marks = all(container, '.rg, .mk, .note, .nub, .arrow, .tag, .gl, .press');
    expect(marks.length).toBeGreaterThan(0);
    for (const el of marks) expect(el.closest('[data-fade]')).not.toBeNull();
  });
});
