import type { Action, RunEvent, Target } from '@dove/contract';
import { expect, test } from 'vitest';
import { keyed, overlayView, unheard } from '#desktop/overlay/marks.js';
import { reduce } from '#desktop/run/reduce.js';
import { idle, type RunState } from '#desktop/run/state.js';

const run = 'r1';
const main = { x_pt: 0, y_pt: 0, width_pt: 1440, height_pt: 900 };
const right = { x_pt: 1440, y_pt: 0, width_pt: 1920, height_pt: 1080 };
const press: Action = {
  kind: 'click',
  target: {
    role: 'button',
    label: 'Send',
    bounds: { x_pt: 1500, y_pt: 40, width_pt: 60, height_pt: 24 },
  },
};
// The island sits at the top of the display, in the middle.
const island = (display: { width_pt: number }) => ({ x_pt: display.width_pt / 2, y_pt: 16 });
// The engine's own word for no place on the screen.
const nowhere: Target = { role: 'other', bounds: { x_pt: 0, y_pt: 0, width_pt: 0, height_pt: 0 } };
const play = (...events: RunEvent[]): RunState =>
  events.reduce((state, event) => reduce(state, event, 0), idle);
const pressing = play(
  { event: 'started', run },
  { event: 'step_started', run, step: 1, action: press, around: [] },
);

test('the step about to press shows a ring and the cursor on its own display, in that display’s points', () => {
  expect(overlayView(pressing, right)).toEqual({
    cursor: {
      at: { x_pt: 90, y_pt: 52 },
      from: island(right),
      pressed: true,
      lit: true,
      tag: 'Pressing Send',
    },
    marks: [
      { kind: 'ring', ring: 'target', bounds: { x_pt: 60, y_pt: 40, width_pt: 60, height_pt: 24 } },
    ],
  });
  expect(overlayView(pressing, main)).toEqual({ marks: [] });
});

test('the ring goes when the step ends; the cursor stays lit with its words and shows the press when it arrives', () => {
  const done = reduce(pressing, { event: 'step_finished', run, step: 1 }, 0);
  expect(overlayView(done, right)).toEqual({
    cursor: {
      at: { x_pt: 90, y_pt: 52 },
      from: island(right),
      pressed: true,
      lit: true,
      tag: 'Pressing Send',
    },
    marks: [],
  });
});

test('a step that types goes to its field without pressing', () => {
  const typing = play(
    { event: 'started', run },
    {
      event: 'step_started',
      run,
      step: 1,
      action: { kind: 'type', target: press.target, characters: 4 },
      around: [],
    },
  );
  expect(overlayView(typing, right)).toEqual({
    cursor: {
      at: { x_pt: 90, y_pt: 52 },
      from: island(right),
      pressed: false,
      lit: true,
      tag: 'Typing 4 characters',
    },
    marks: [],
  });
});

test('a takeover clears every mark, and the cursor stops where it is', () => {
  const taken = reduce(pressing, { event: 'paused', run, reason: { kind: 'person_took_over' } }, 0);
  expect(overlayView(taken, right)).toEqual({
    cursor: {
      at: { x_pt: 90, y_pt: 52 },
      from: island(right),
      pressed: false,
      lit: false,
      paused: true,
    },
    marks: [],
    taken: true,
  });
});

test('nothing going on draws nothing', () => {
  expect(overlayView(idle, main)).toEqual({ marks: [] });
});

const asked = play(
  { event: 'started', run },
  { event: 'annotation', run, mark: { kind: 'highlight', bounds: press.target.bounds } },
  {
    event: 'approval_needed',
    run,
    approval: {
      id: 'a1',
      asked_at_unix_s: 0,
      act: {
        kind: 'unknown',
        place: { app: { id: 'a', name: 'A' }, window: 1, target: press.target, around: [] },
      },
    },
  },
);
const ringed = {
  marks: [
    {
      kind: 'ring',
      ring: 'highlight',
      bounds: { x_pt: 60, y_pt: 40, width_pt: 60, height_pt: 24 },
    },
  ],
};

test('the target of an approval is ringed while its card asks, and the cursor rests on it, dark', () => {
  expect(overlayView(asked, right)).toEqual({
    ...ringed,
    cursor: {
      at: { x_pt: 90, y_pt: 52 },
      from: island(right),
      pressed: false,
      lit: false,
      paused: true,
    },
  });
  expect(overlayView(asked, main)).toEqual({ marks: [] });
});

test('the approval’s ring goes when the person says no, when it expires, and when the run ends', () => {
  const settled = (settlement: 'denied' | 'expired') =>
    reduce(asked, { event: 'approval_settled', run, approval: 'a1', settlement }, 0);
  expect(overlayView(settled('denied'), right)).toEqual({ marks: [] });
  expect(overlayView(settled('expired'), right)).toEqual({ marks: [] });
  expect(overlayView(reduce(asked, { event: 'stopped', run }, 0), right)).toEqual({ marks: [] });
  const finished = reduce(
    asked,
    { event: 'finished', run, summary: 'Sent', check: { kind: 'seen', what: 'Sent' } },
    0,
  );
  expect(overlayView(finished, right)).toEqual({ marks: [] });
});

// The island's display: the cursor waits just under the island, in the middle.
const rest = { x_pt: 720, y_pt: 64 };
const opening: RunEvent = {
  event: 'step_started',
  run,
  step: 1,
  action: { kind: 'open_app', app: { id: 'a', name: 'A' } },
  around: [],
};
const ended: RunEvent = { event: 'stopped', run };

test('once the key is let go or a typed request is sent, it waits under the island, dark', () => {
  expect(overlayView(play({ event: 'started', run }), main)).toEqual({
    cursor: { at: rest, from: rest, pressed: false, lit: false },
    marks: [],
  });
});

test('an open-only run keeps it under the island, lit with its words, then dark where it was', () => {
  const going = play({ event: 'started', run }, opening);
  expect(overlayView(going, main).cursor).toEqual({
    at: rest,
    from: rest,
    pressed: false,
    lit: true,
    tag: 'Opening A',
  });
  expect(overlayView(going, right).cursor).toBeUndefined();
  expect(overlayView(reduce(going, ended, 0), main)).toEqual({
    cursor: { at: rest, from: rest, pressed: false, lit: false, ending: true },
    marks: [],
  });
});

test('a menu command, which has no place, never sends it anywhere', () => {
  const menu = play(
    { event: 'started', run },
    {
      event: 'step_started',
      run,
      step: 1,
      action: { kind: 'click', target: { ...nowhere, role: 'menu_item', label: 'Save' } },
      around: [],
    },
  );
  expect(overlayView(menu, main)).toEqual({
    cursor: { at: rest, from: rest, pressed: false, lit: true, tag: 'Pressing Save' },
    marks: [],
  });
});

test('while a later step has no place, it stays at its last real place, lit with that step’s words', () => {
  const later = [
    { event: 'step_finished', run, step: 1 },
    { event: 'step_started', run, step: 2, action: { kind: 'click', target: nowhere }, around: [] },
  ] satisfies RunEvent[];
  expect(
    overlayView(
      later.reduce((state, event) => reduce(state, event, 0), pressing),
      right,
    ),
  ).toEqual({
    cursor: {
      at: { x_pt: 90, y_pt: 52 },
      from: island(right),
      pressed: false,
      lit: true,
      tag: 'Pressing a button',
    },
    marks: [],
  });
});

test('a run that ends 20 ms after its only press keeps the press and waits where it pressed, dark', () => {
  const over = [
    { event: 'step_finished', run, step: 1 },
    { event: 'finished', run, summary: 'Sent', check: { kind: 'seen', what: 'Sent' } },
  ] satisfies RunEvent[];
  const state = over.reduce((now, event) => reduce(now, event, 20), pressing);
  expect(overlayView(state, right)).toEqual({
    cursor: {
      at: { x_pt: 90, y_pt: 52 },
      from: island(right),
      pressed: true,
      lit: false,
      ending: true,
    },
    marks: [],
  });
});

test('a new press clears it at once, while held and after, and the next run brings it back', () => {
  const over = reduce(pressing, ended, 0);
  const down = keyed(unheard, over, 'pressed', false);
  expect(overlayView(over, right, down).cursor).toBeUndefined();
  const up = keyed(down, over, 'released', false);
  expect(overlayView(over, right, up).cursor).toBeUndefined();
  const next = reduce(over, { event: 'started', run: 'r2' }, 0);
  expect(overlayView(next, main, keyed(up, next, 'released', true)).cursor?.at).toEqual(rest);
});

test('it rests only on the island’s display', () => {
  const going = play({ event: 'started', run });
  const elsewhere = keyed(unheard, idle, 'released', false);
  expect(overlayView(going, main, elsewhere).cursor).toBeUndefined();
  const there = keyed(unheard, idle, 'released', true);
  expect(overlayView(going, right, there).cursor?.at).toEqual({ x_pt: 960, y_pt: 64 });
});

test('a press while a card asks belongs to the card and clears nothing', () => {
  const down = keyed(unheard, asked, 'pressed', false);
  expect(down.down).toBe(false);
  expect(overlayView(asked, right, down).cursor?.at).toEqual({ x_pt: 90, y_pt: 52 });
});

test('a slow answer says so beside the cursor', () => {
  const slow = reduce(pressing, { event: 'waiting_for_model', run, usual_s: 3 }, 0);
  expect(overlayView(slow, right).cursor?.tag).toBe('Waiting for an answer');
});

test('when the run ends, the marks go and the cursor waits where it was, dark and without words', () => {
  const view = overlayView(reduce(pressing, ended, 0), right);
  expect(view.marks).toEqual([]);
  expect(view.cursor).toMatchObject({ lit: false, ending: true });
  expect(view.cursor?.tag).toBeUndefined();
});

test('a run that waits for the person shows it waits; one that works, thinks or ended does not', () => {
  const paused = reduce(pressing, { event: 'paused', run, reason: { kind: 'person_paused' } }, 0);
  const question = reduce(
    pressing,
    {
      event: 'question_asked',
      run,
      question: { id: 'q1', text: 'Which one?', choices: ['A', 'B'] },
    },
    0,
  );
  const slow = reduce(pressing, { event: 'waiting_for_model', run, usual_s: 3 }, 0);
  const views = [paused, question, pressing, slow, reduce(pressing, ended, 0)];
  expect(views.map((state) => overlayView(state, right).cursor?.paused)).toEqual([
    true,
    true,
    undefined,
    undefined,
    undefined,
  ]);
});
