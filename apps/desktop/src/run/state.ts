import type {
  Action,
  Approval,
  Mark,
  PauseReason,
  Question,
  Rect,
  RetryReason,
  RunEvent,
  RunId,
  Settlement,
  ShortText,
  StepId,
} from '@dove/contract';

type StepStatus = 'working' | 'retrying' | 'done' | 'unknown' | 'answered';

export type StepView = {
  readonly step: StepId;
  readonly action: Action;
  readonly around: readonly string[];
  readonly status: StepStatus;
  readonly retry: RetryReason | null;
};

type Ending = Extract<RunEvent, { event: 'finished' | 'stopped' | 'failed' }>;

export type RunState = {
  readonly run: RunId | null;
  readonly started_ms: number | null;
  readonly ended_ms: number | null;
  readonly listening: boolean;
  readonly transcript: string;
  readonly ready: Rect | null;
  readonly steps: readonly StepView[];
  readonly approvals: readonly Approval[];
  /** The engine's newest time for an approval it held or let run again. */
  readonly timed: Extract<RunEvent, { event: 'approval_timed' }> | null;
  readonly settled: {
    readonly approval: Approval;
    readonly settlement: Settlement;
    readonly at_ms: number;
  } | null;
  readonly question: Question | null;
  readonly mark: Mark | null;
  readonly pause: PauseReason | null;
  readonly course: {
    readonly replaced: ShortText | null;
    readonly now: ShortText;
    readonly at_ms: number;
  } | null;
  readonly waiting: { readonly since_ms: number; readonly usual_s: number | null } | null;
  readonly ending: Ending | null;
};

export const idle: RunState = {
  run: null,
  started_ms: null,
  ended_ms: null,
  listening: false,
  transcript: '',
  ready: null,
  steps: [],
  approvals: [],
  timed: null,
  settled: null,
  question: null,
  mark: null,
  pause: null,
  course: null,
  waiting: null,
  ending: null,
};
