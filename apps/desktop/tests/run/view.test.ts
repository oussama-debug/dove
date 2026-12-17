import type { Approval, KeyChord, RunEvent, Target } from '@dove/contract';
import { describe, expect, test } from 'vitest';
import { reduce } from '#desktop/run/reduce.js';
import { idle, type RunState } from '#desktop/run/state.js';
import { FOLD_MS, START_MS, islandView, resting, type BarState } from '#desktop/run/view.js';

const run = 'r1';
const app = { id: 'org.example.jotter', name: 'Jotter' };
const at = 1_000_000;
const play = (...events: RunEvent[]): RunState =>
  events.reduce((state, event) => reduce(state, event, at), idle);
const started = play({ event: 'started', run });
const kindOf = (state: RunState, bar: BarState = resting, now = at) => {
  const view = islandView(state, bar, now);
  return view.kind === 'line'
    ? `${view.line.word}${view.line.folded ? ', folded' : ''}`
    : view.kind;
};

const placeless: Target = {
  role: 'other',
  bounds: { x_pt: 0, y_pt: 0, width_pt: 0, height_pt: 0 },
};
const keys: KeyChord = {
  modifiers: { command: true, option: false, control: false, shift: false },
  key: 'q',
};

// The time left and the time in all that a card shows at this wall-clock second.
const time = (state: RunState, unix_s: number) => {
  const view = islandView(state, resting, unix_s * 1000);
  return view.kind === 'card' ? [view.card.left_s, view.card.total_s] : [];
};

const card = (state: RunState) => {
  const view = islandView(state, resting, at);
  return view.kind === 'card' ? view.card.id : view.kind;
};

test('nothing going on is the resting island', () => {
  expect(kindOf(idle)).toBe('idle');
});

test('the island answers the press at once, before any event', () => {
  expect(kindOf(idle, { ...resting, held: { at, during: false, typing: false } })).toBe(
    'Listening',
  );
});

test('typing is its own view', () => {
  expect(islandView(idle, { ...resting, typing: 'new note' }, at)).toEqual({
    kind: 'typing',
    words: 'new note',
  });
});

test('the first sentence stays open, then folds', () => {
  const working = play(
    { event: 'started', run },
    { event: 'step_started', run, step: 1, action: { kind: 'open_app', app }, around: [] },
  );
  const bar = { ...resting, stepped_ms: at };
  expect(kindOf(working, bar, at + FOLD_MS - 1)).toBe('Working');
  expect(kindOf(working, bar, at + FOLD_MS)).toBe('Working, folded');
});

test('an approval, a question and an unknown result each show their card', () => {
  const approval: Approval = {
    id: 'a1',
    asked_at_unix_s: 1,
    act: {
      kind: 'unknown',
      place: {
        app,
        window: 1,
        target: { role: 'button', bounds: { x_pt: 0, y_pt: 0, width_pt: 1, height_pt: 1 } },
        around: [],
      },
    },
  };
  const asked = play({ event: 'started', run }, { event: 'approval_needed', run, approval });
  const question = reduce(
    started,
    { event: 'question_asked', run, question: { id: 'q1', text: 'Which?', choices: ['A', 'B'] } },
    at,
  );
  const unknown = play(
    { event: 'started', run },
    { event: 'step_started', run, step: 2, action: { kind: 'open_app', app }, around: [] },
    { event: 'result_unknown', run, step: 2, action: { kind: 'open_app', app } },
  );
  expect([card(asked), card(question), card(unknown)]).toEqual(['a1', 'q1', 'step-2']);
});

test('an approval’s time is the engine’s: held, it stands; let go, it counts on from there', () => {
  const approval: Approval = {
    id: 'a1',
    asked_at_unix_s: 1000,
    expires_at_unix_s: 1060,
    act: { kind: 'shortcut', place: { app, window: 1, target: placeless, around: [] }, keys },
  };
  const asked = play({ event: 'started', run }, { event: 'approval_needed', run, approval });
  const timed = (expires_at_unix_s: number, held_s: number | null, approval = 'a1') =>
    reduce(asked, { event: 'approval_timed', run, approval, expires_at_unix_s, held_s }, at);
  expect(time(asked, 1020)).toEqual([40, 60]);
  expect(time(timed(1300, 40), 1200)).toEqual([40, 60]);
  expect(time(timed(1300, 40), 1270)).toEqual([30, 60]);
  expect(time(timed(1140, null), 1110)).toEqual([30, 60]);
  // A new time for a card that is no longer the one asked changes nothing.
  expect(time(timed(1300, 5, 'a0'), 1020)).toEqual([40, 60]);
});

test('a run that ended shows how, then rests', () => {
  const done = reduce(
    started,
    {
      event: 'finished',
      run,
      summary: 'Opened Jotter',
      check: { kind: 'seen', what: 'Jotter is in front' },
    },
    at,
  );
  expect(kindOf(done)).toBe('Done');
  expect(kindOf(done, resting, at + 6000)).toBe('idle');
  expect(kindOf(done, { ...resting, quiet: true })).toBe('idle');
});

test('words being heard are shown as they come', () => {
  const hearing = play(
    { event: 'started', run },
    { event: 'listening', run },
    { event: 'transcript', run, text: 'open no', stage: 'partial' },
  );
  expect(
    islandView(hearing, { ...resting, held: { at, during: false, typing: false } }, at),
  ).toMatchObject({
    kind: 'line',
    line: { heard: true },
  });
});

describe('the resting island', () => {
  const opened = { ...resting, opened_ms: at };

  test('at start it says what it is and how to call it, then rests', () => {
    expect(islandView(idle, opened, at)).toEqual({ kind: 'hover', keys: '⌥Space', welcome: true });
    expect(islandView(idle, opened, at + START_MS - 1)).toEqual({
      kind: 'hover',
      keys: '⌥Space',
      welcome: true,
    });
    expect(kindOf(idle, opened, at + START_MS)).toBe('idle');
  });

  test('pointed at, it says the same until the pointer leaves', () => {
    expect(kindOf(idle, { ...resting, pointing: true })).toBe('hover');
  });

  test('pointed at after the start, it is no welcome', () => {
    expect(islandView(idle, { ...opened, pointing: true }, at + START_MS)).toEqual({
      kind: 'hover',
      keys: '⌥Space',
      welcome: false,
    });
  });

  test('a press, a run or a card takes over at once', () => {
    expect(
      kindOf(idle, { ...opened, pointing: true, held: { at, during: false, typing: false } }),
    ).toBe('Listening');
    expect(kindOf(started, { ...opened, pointing: true })).toBe('Listening');
  });

  test('another app holding the shortcut is not hidden by the start', () => {
    expect(kindOf(idle, { ...opened, pointing: true, taken: true })).toBe('Taken');
  });
});
