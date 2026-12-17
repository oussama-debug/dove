import type { Action, Approval, RunEvent, Target } from '@dove/contract';
import { expect, test } from 'vitest';
import { reduce } from '../../src/run/reduce.js';
import { idle, type RunState } from '../../src/run/state.js';

const RUN = '7f3c2a1e-0b4d-4e8a-9c6f-2d1e5b7a9c30';
const OTHER = '0b5e9d2c-6a71-4f3e-8d20-9c4b1a7e5f63';
const bounds = { x_pt: 0, y_pt: 0, width_pt: 64, height_pt: 28 };
const send: Target = { role: 'button', label: 'Send', bounds };
const click: Action = { kind: 'click', target: send };

const approval = (id: string): Approval => ({
  id,
  asked_at_unix_s: 1,
  expires_at_unix_s: 61,
  act: {
    kind: 'delete',
    place: { app: { id: 'org.example.files', name: 'Filer' }, window: 1, target: send, around: [] },
    what: 'Files',
  },
  people: null,
  can_undo: true,
  warning: null,
});

const through = (events: readonly RunEvent[], from: RunState = idle, at_ms = 1000) =>
  events.reduce((state, event) => reduce(state, event, at_ms), from);

const started = through([{ event: 'started', run: RUN }]);

test('late events change nothing', () => {
  const over = through([{ event: 'stopped', run: RUN }], started);
  const late: RunEvent[] = [
    { event: 'step_started', run: RUN, step: 1, action: click, around: [] },
    { event: 'approval_needed', run: RUN, approval: approval(OTHER) },
    { event: 'finished', run: RUN, summary: 'Done', check: { kind: 'seen', what: 'It' } },
  ];
  expect(late.map((event) => reduce(over, event, 2000))).toStrictEqual([over, over, over]);
  expect(late.every((event) => reduce(over, event, 2000) === over)).toBe(true);
});

test('an event for another run changes nothing', () => {
  expect(
    reduce(started, { event: 'step_started', run: OTHER, step: 1, action: click, around: [] }, 1),
  ).toBe(started);
});

test('settling another approval, or one twice, changes nothing', () => {
  const asked = through(
    [{ event: 'approval_needed', run: RUN, approval: approval(OTHER) }],
    started,
  );
  const settled = reduce(
    asked,
    { event: 'approval_settled', run: RUN, approval: OTHER, settlement: 'allowed' },
    1,
  );
  expect(
    reduce(asked, { event: 'approval_settled', run: RUN, approval: RUN, settlement: 'allowed' }, 1),
  ).toBe(asked);
  expect(
    reduce(
      settled,
      { event: 'approval_settled', run: RUN, approval: OTHER, settlement: 'denied' },
      1,
    ),
  ).toBe(settled);
});

test('two approvals queue oldest first', () => {
  const both = through(
    [
      { event: 'approval_needed', run: RUN, approval: approval(RUN) },
      { event: 'approval_needed', run: RUN, approval: approval(OTHER) },
    ],
    started,
  );
  const next = reduce(
    both,
    { event: 'approval_settled', run: RUN, approval: RUN, settlement: 'allowed' },
    1,
  );
  expect([both.approvals.map(({ id }) => id), next.approvals.map(({ id }) => id)]).toStrictEqual([
    [RUN, OTHER],
    [OTHER],
  ]);
});

const point: RunEvent = {
  event: 'annotation',
  run: RUN,
  mark: { kind: 'point', at: { x_pt: 4, y_pt: 8 } },
};
const highlight: RunEvent = { event: 'annotation', run: RUN, mark: { kind: 'highlight', bounds } };

test('one mark at a time: a new one replaces it', () => {
  expect(through([point, highlight], started).mark).toStrictEqual({ kind: 'highlight', bounds });
});

test.each<[string, RunEvent]>([
  ['the next step', { event: 'step_started', run: RUN, step: 2, action: click, around: [] }],
  ['a takeover', { event: 'paused', run: RUN, reason: { kind: 'person_took_over' } }],
  ['the end', { event: 'stopped', run: RUN }],
])('%s clears the mark', (_, event) => {
  expect(through([highlight, event], started).mark).toBeNull();
});

test('a retried step keeps why it was retried', () => {
  const step: RunEvent = { event: 'step_started', run: RUN, step: 1, action: click, around: [] };
  const moved = through(
    [step, { event: 'step_retried', run: RUN, step: 1, reason: 'moved' }],
    started,
  );
  const pressed = reduce(
    moved,
    { event: 'step_retried', run: RUN, step: 1, reason: 'no_effect' },
    1,
  );
  expect([moved.steps[0]?.retry, pressed.steps[0]?.retry]).toStrictEqual(['moved', 'no_effect']);
});

test('the last settled approval is kept with its settlement and time', () => {
  const asked = through(
    [{ event: 'approval_needed', run: RUN, approval: approval(OTHER) }],
    started,
  );
  const settled = reduce(
    asked,
    { event: 'approval_settled', run: RUN, approval: OTHER, settlement: 'changed' },
    4200,
  );
  expect(settled.settled).toStrictEqual({
    approval: approval(OTHER),
    settlement: 'changed',
    at_ms: 4200,
  });
});

test('the run keeps when it started, changed course and ended', () => {
  const begun = reduce(idle, { event: 'started', run: RUN }, 1000);
  const course = reduce(
    begun,
    { event: 'course_changed', run: RUN, replaced: 'Thursday', now: 'Friday' },
    3000,
  );
  const over = reduce(course, { event: 'stopped', run: RUN }, 5000);
  expect([over.started_ms, over.course, over.ended_ms]).toStrictEqual([
    1000,
    { replaced: 'Thursday', now: 'Friday', at_ms: 3000 },
    5000,
  ]);
});

test('waiting for the model clears the question', () => {
  const question = { id: OTHER, text: 'Which Sam?', choices: [] };
  const asked = through([{ event: 'question_asked', run: RUN, question }], started);
  expect(
    reduce(asked, { event: 'waiting_for_model', run: RUN, usual_s: 4 }, 1).question,
  ).toBeNull();
});

test('after result_unknown the step is never shown as done', () => {
  const state = through(
    [
      { event: 'step_started', run: RUN, step: 1, action: click, around: [] },
      { event: 'result_unknown', run: RUN, step: 1, action: click },
      { event: 'step_finished', run: RUN, step: 1 },
    ],
    started,
  );
  expect(state.steps.map(({ status }) => status)).toStrictEqual(['unknown']);
});

test('waiting for the model keeps when it began, so the UI can count', () => {
  const state = reduce(started, { event: 'waiting_for_model', run: RUN, usual_s: 4 }, 7300);
  expect(state.waiting).toStrictEqual({ since_ms: 7300, usual_s: 4 });
});

test('the end clears getting ready and listening', () => {
  const window = { x_pt: 0, y_pt: 0, width_pt: 900, height_pt: 600 };
  const busy = through(
    [
      { event: 'getting_ready', run: RUN, window },
      { event: 'listening', run: RUN },
    ],
    started,
  );
  const over = reduce(busy, { event: 'failed', run: RUN, failure: { kind: 'unexpected' } }, 2000);
  expect([busy.ready, busy.listening, over.ready, over.listening]).toStrictEqual([
    window,
    true,
    null,
    false,
  ]);
});

test('a run stopped while it only listened leaves no trace', () => {
  const listened = through([{ event: 'listening', run: RUN }], started);
  expect(reduce(listened, { event: 'stopped', run: RUN }, 2000)).toBe(idle);
});

test('a run stopped after words were heard shows its end', () => {
  const heard = through(
    [
      { event: 'listening', run: RUN },
      { event: 'transcript', run: RUN, text: 'open the', stage: 'partial' },
    ],
    started,
  );
  expect(reduce(heard, { event: 'stopped', run: RUN }, 2000).ending).toStrictEqual({
    event: 'stopped',
    run: RUN,
  });
});
