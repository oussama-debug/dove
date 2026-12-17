import type { RunEvent, StepId } from '@dove/contract';
import { idle, type RunState, type StepView } from './state.js';

type Of<K extends RunEvent['event']> = Extract<RunEvent, { event: K }>;

const change = (state: RunState, step: StepId, update: (view: StepView) => StepView): RunState => {
  const found = state.steps.find((view) => view.step === step);
  if (found === undefined || found.status === 'unknown') return state;
  return { ...state, steps: state.steps.map((view) => (view === found ? update(view) : view)) };
};

/** The person said whether the step happened, so its card closes at once and takes no second answer. */
export const answered = (state: RunState, step: StepId): RunState => ({
  ...state,
  steps: state.steps.map((view) =>
    view.step === step && view.status === 'unknown' ? { ...view, status: 'answered' } : view,
  ),
});

function steps(
  state: RunState,
  event: Of<'step_started' | 'step_finished' | 'step_retried' | 'result_unknown'>,
) {
  switch (event.event) {
    case 'step_started': {
      const view: StepView = {
        step: event.step,
        action: event.action,
        around: event.around,
        status: 'working',
        retry: null,
      };
      const kept = state.steps.filter((known) => known.step !== event.step);
      return {
        ...state,
        steps: [...kept, view],
        question: null,
        waiting: null,
        ready: null,
        mark: null,
      };
    }
    case 'step_finished':
      return change(state, event.step, (view) => ({ ...view, status: 'done' }));
    case 'step_retried':
      return change(state, event.step, (view) => ({
        ...view,
        status: 'retrying',
        retry: event.reason,
      }));
    case 'result_unknown':
      return change(state, event.step, (view) => ({ ...view, status: 'unknown' }));
    default:
      event satisfies never;
      throw new Error('unreachable');
  }
}

function approvals(
  state: RunState,
  event: Of<'approval_needed' | 'approval_settled' | 'approval_timed'>,
  at_ms: number,
) {
  switch (event.event) {
    case 'approval_needed':
      return state.approvals.some(({ id }) => id === event.approval.id)
        ? state
        : { ...state, approvals: [...state.approvals, event.approval] };
    case 'approval_timed':
      return { ...state, timed: event };
    case 'approval_settled': {
      const approval = state.approvals.find(({ id }) => id === event.approval);
      if (approval === undefined) return state;
      const left = state.approvals.filter((waiting) => waiting !== approval);
      return {
        ...state,
        approvals: left,
        settled: { approval, settlement: event.settlement, at_ms },
        // The ring shows what the card asked to press; it stays only for the press that was allowed.
        mark: event.settlement === 'allowed' ? state.mark : null,
      };
    }
    default:
      event satisfies never;
      throw new Error('unreachable');
  }
}

function talk(
  state: RunState,
  event: Of<'listening' | 'transcript' | 'getting_ready' | 'course_changed'>,
  at_ms: number,
) {
  switch (event.event) {
    case 'listening':
      return { ...state, listening: true };
    case 'transcript':
      return { ...state, transcript: event.text, listening: event.stage === 'partial' };
    case 'getting_ready':
      return { ...state, ready: event.window, listening: false };
    case 'course_changed':
      return { ...state, course: { replaced: event.replaced ?? null, now: event.now, at_ms } };
    default:
      event satisfies never;
      throw new Error('unreachable');
  }
}

const end = (
  state: RunState,
  ending: Of<'finished' | 'stopped' | 'failed'>,
  at_ms: number,
): RunState => ({
  ...state,
  ending,
  ended_ms: at_ms,
  approvals: [],
  question: null,
  mark: null,
  waiting: null,
  pause: null,
  ready: null,
  listening: false,
});

function apply(state: RunState, event: Exclude<RunEvent, Of<'started'>>, at_ms: number): RunState {
  switch (event.event) {
    case 'step_started':
    case 'step_finished':
    case 'step_retried':
    case 'result_unknown':
      return steps(state, event);
    case 'approval_needed':
    case 'approval_settled':
    case 'approval_timed':
      return approvals(state, event, at_ms);
    case 'listening':
    case 'transcript':
    case 'getting_ready':
    case 'course_changed':
      return talk(state, event, at_ms);
    case 'question_asked':
      return { ...state, question: event.question };
    case 'annotation':
      return { ...state, mark: event.mark };
    case 'waiting_for_model':
      return {
        ...state,
        question: null,
        waiting: { since_ms: at_ms, usual_s: event.usual_s ?? null },
      };
    case 'paused':
      return {
        ...state,
        pause: event.reason,
        mark: event.reason.kind === 'person_took_over' ? null : state.mark,
      };
    case 'resumed':
      return { ...state, pause: null };
    case 'stopped':
      return heardNothing(state) ? idle : end(state, event, at_ms);
    case 'finished':
    case 'failed':
      return end(state, event, at_ms);
    default:
      event satisfies never;
      throw new Error('unreachable');
  }
}

/** A run that only listened, such as for a cough, leaves as if it never came when it is stopped. */
const heardNothing = (state: RunState): boolean =>
  state.listening && state.transcript === '' && state.steps.length === 0;

export function reduce(state: RunState, event: RunEvent, at_ms: number): RunState {
  if (event.event === 'started') {
    return state.run === null || state.ending !== null
      ? { ...idle, run: event.run, started_ms: at_ms }
      : state;
  }
  if (event.run !== state.run || state.ending !== null) return state;
  return apply(state, event, at_ms);
}
