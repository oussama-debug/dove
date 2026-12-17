import type { Action, Approval, Question, StepId } from '@dove/contract';
import type { IslandView, Line } from '@dove/ui/island';
import { approvalCard, questionCard, unknownCard } from '#desktop/words/card.js';
import {
  corrected,
  failureLine,
  finishedLine,
  heard,
  pauseLine,
  pressed,
  retryLine,
  slow,
  stepText,
  stoppedLine,
  takenLine,
  working,
} from '#desktop/words/line.js';
import type { RunState } from './state.js';

/** What the bar knows besides the run: the shortcut, the typing field, and what it was told by the shell. */
export type BarState = {
  /** The shortcut is down: since when, and whether a run was going or the field was open at the press. */
  readonly held: {
    readonly at: number;
    readonly during: boolean;
    readonly typing: boolean;
  } | null;
  readonly typing: string | null;
  /** The shortcut was pressed while a card waits: the card has the keyboard until it is answered or no card waits. */
  readonly answering: boolean;
  /** Another app holds the shortcut. */
  readonly taken: boolean;
  /** A tap threw its words away: the run it ends is not shown. */
  readonly quiet: boolean;
  /** The shell refused a command. */
  readonly refused: boolean;
  /** When the first step of this run started, so its sentence folds on time. */
  readonly stepped_ms: number | null;
  /** When the page started: the island says what it is for a while. */
  readonly opened_ms: number;
  /** The pointer rests on the resting island. */
  readonly pointing: boolean;
};

export const resting: BarState = {
  held: null,
  typing: null,
  answering: false,
  taken: false,
  quiet: false,
  refused: false,
  stepped_ms: null,
  opened_ms: Number.NEGATIVE_INFINITY,
  pointing: false,
};

/** The sentence stays open this long, then folds. An ended run stays this long. */
export const FOLD_MS = 1200;
export const ENDED_MS = 6000;
/** At start the island says what it is and how to call it, this long. */
export const START_MS = 6000;
const KEYS = '⌥Space';
const CORRECTED_MS = 1200;

export type Asking =
  | { readonly kind: 'approval'; readonly approval: Approval }
  | { readonly kind: 'question'; readonly question: Question }
  | { readonly kind: 'unknown'; readonly step: StepId; readonly action: Action };

/** The one thing the run waits on the person for, oldest approval first. Only its card takes an answer. */
export function asking(run: RunState): Asking | null {
  if (run.run === null || run.ending !== null) return null;
  const [approval] = run.approvals;
  if (approval) return { kind: 'approval', approval };
  if (run.question) return { kind: 'question', question: run.question };
  // Asked only while it is the newest step: a later step means the run went on.
  const newest = run.steps.at(-1);
  return newest?.status === 'unknown'
    ? { kind: 'unknown', step: newest.step, action: newest.action }
    : null;
}

const cardOf = (ask: Asking, run: RunState, at: number): IslandView => {
  switch (ask.kind) {
    case 'approval':
      // Press twice comes from settings, which this build does not have.
      return { kind: 'card', card: approvalCard(ask.approval, at / 1000, false, run.timed) };
    case 'question':
      return { kind: 'card', card: questionCard(ask.question) };
    case 'unknown':
      return { kind: 'card', card: unknownCard(ask.step, ask.action) };
    default:
      ask satisfies never;
      throw new Error('unreachable');
  }
};

function ending(run: RunState): Line | null {
  const end = run.ending;
  if (end === null) return null;
  switch (end.event) {
    case 'finished':
      return finishedLine(
        end.summary,
        end.check,
        Math.round(((run.ended_ms ?? 0) - (run.started_ms ?? 0)) / 1000),
      );
    case 'stopped':
      return stoppedLine(end.not_done ?? null);
    case 'failed':
      return failureLine(end.failure);
    default:
      end satisfies never;
      throw new Error('unreachable');
  }
}

function going(run: RunState, bar: BarState, at: number): Line {
  if (run.listening) return heard(run.transcript, true);
  if (run.pause) return pauseLine(run.pause);
  if (run.course && at - run.course.at_ms < CORRECTED_MS)
    return corrected(run.course.replaced, run.course.now);
  if (run.waiting) return slow(Math.floor((at - run.waiting.since_ms) / 1000), run.waiting.usual_s);
  const step = run.steps.at(-1);
  if (step?.retry && step.status === 'retrying') return retryLine(step.retry);
  if (step)
    return working(
      stepText(step.action),
      bar.stepped_ms !== null && at - bar.stepped_ms >= FOLD_MS,
    );
  return run.transcript ? working([run.transcript], false) : pressed(true);
}

/**
 * The island for this moment. It draws only what the run and the shortcut said. `at` is wall-clock
 * milliseconds, because an approval's time left counts from it.
 */
export function islandView(run: RunState, bar: BarState, at: number): IslandView {
  if (bar.typing !== null) return { kind: 'typing', words: bar.typing };
  const ask = asking(run);
  if (ask) return cardOf(ask, run, at);
  const during = run.run !== null && run.ending === null;
  if (bar.held) {
    const line = run.listening && run.transcript ? heard(run.transcript, during) : pressed(during);
    return { kind: 'line', line };
  }
  if (during) return { kind: 'line', line: going(run, bar, at) };
  const end = ending(run);
  if (end && !bar.quiet && at - (run.ended_ms ?? 0) < ENDED_MS) return { kind: 'line', line: end };
  if (bar.refused) return { kind: 'line', line: failureLine({ kind: 'unexpected' }) };
  if (bar.taken) return { kind: 'line', line: takenLine };
  const welcome = at - bar.opened_ms < START_MS;
  if (bar.pointing || welcome) return { kind: 'hover', keys: KEYS, welcome };
  return { kind: 'idle' };
}
