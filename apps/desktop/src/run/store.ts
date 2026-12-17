import type { Permission, RunCommand, RunId } from '@dove/contract';
import type { Answer, IslandAct } from '@dove/ui/island';
import { createStore as zustand } from 'zustand/vanilla';
import type { Client, Message } from '#desktop/client/client.js';
import { answered, reduce } from './reduce.js';
import { idle, type RunState } from './state.js';
import { asking, resting, type Asking, type BarState } from './view.js';

/** Shorter than this, a press of the shortcut is a tap: it opens typing, or stops a run. */
export const TAP_MS = 300;

export type Island = {
  readonly run: RunState;
  readonly bar: BarState;
  readonly hear: (message: Message) => void;
  readonly press: (at: number) => void;
  readonly release: (at: number) => void;
  readonly taken: () => void;
  /** The shell says the pointer came onto the island, or left it. */
  readonly point: (pointing: boolean) => void;
  /** The shell refused a command or a listener. */
  readonly refuse: () => void;
  readonly act: (act: IslandAct) => void;
  readonly answer: (card: string, answer: Answer) => void;
  readonly words: (words: string) => void;
  readonly start: () => void;
  readonly escape: () => void;
};

const going = ({ run, ending }: RunState) => run !== null && ending === null;

// The permission the island asks to turn on, from what it shows.
function missing({ ending, pause }: RunState): Permission | null {
  if (pause?.kind === 'permission_off') return pause.permission;
  if (ending?.event !== 'failed') return null;
  const { failure } = ending;
  if (failure.kind === 'permission_missing') return failure.permission;
  return failure.kind === 'nothing_heard' ? 'microphone' : null;
}

type Hands = {
  readonly stop: () => void;
  readonly resume: () => void;
  readonly send: (command: RunCommand) => void;
  readonly refused: () => void;
  readonly client: Client;
  readonly get: () => Island;
  readonly bar: (change: Partial<BarState>) => void;
  readonly runId: () => RunId | null;
};

function actOn(act: IslandAct, hands: Hands): void {
  const { run } = hands.get();
  switch (act) {
    case 'stop':
      return hands.stop();
    case 'carry_on':
    case 'ask_again':
      return hands.resume();
    case 'try_again':
      if (run.transcript) hands.send({ command: 'start', instruction: run.transcript });
      return;
    case 'fix_words':
      return hands.bar({ typing: run.transcript });
    case 'turn_on': {
      if (run.ending?.event === 'failed' && run.ending.failure.kind === 'speech_turned_off') {
        hands.client.app({ command: 'open_speech_settings' }).catch(hands.refused);
        return;
      }
      const permission = missing(run);
      if (permission)
        hands.client.app({ command: 'request_permission', permission }).catch(hands.refused);
      return;
    }
    case 'show':
    case 'open_app':
      return;
    default:
      act satisfies never;
      throw new Error('unreachable');
  }
}

/** The command an answer sends: only to the card that waits now, so a settled or replaced card sends nothing. */
export function answerFor(
  ask: Asking | null,
  run: RunId | null,
  card: string,
  answer: Answer,
): RunCommand | null {
  if (ask === null || run === null) return null;
  switch (ask.kind) {
    case 'approval':
      if (ask.approval.id !== card || answer.kind === 'pick') return null;
      return { command: answer.kind === 'yes' ? 'approve' : 'deny', approval: card };
    case 'question':
      if (ask.question.id !== card || answer.kind !== 'pick') return null;
      return {
        command: 'answer_question',
        run,
        question: card,
        answer: { kind: 'choice', index: answer.index },
      };
    case 'unknown':
      if (`step-${ask.step}` !== card || answer.kind !== 'pick') return null;
      return {
        command: 'answer_unknown',
        run,
        step: ask.step,
        answer: answer.index === 0 ? 'happened' : 'did_not_happen',
      };
    default:
      ask satisfies never;
      throw new Error('unreachable');
  }
}

// The approval the island shows now: the only card whose time a pointer on the island holds. Behind
// the typing field it is not shown, so it is not held.
const holdable = ({ run, bar }: Pick<Island, 'run' | 'bar'>) => {
  const ask = asking(run);
  return ask?.kind === 'approval' && bar.typing === null ? ask.approval.id : null;
};

type Set = (change: Partial<Island>) => void;

function handsFor(client: Client, set: Set, get: () => Island): Hands {
  const bar = (change: Partial<BarState>) => set({ bar: { ...get().bar, ...change } });
  const refused = () => bar({ refused: true });
  const send = (command: RunCommand) => {
    client.run(command).catch(refused);
  };
  const runId = () => {
    const { run } = get();
    return going(run) ? run.run : null;
  };
  const to = (command: 'stop' | 'resume') => () => {
    const run = runId();
    if (run !== null) send({ command, run });
  };
  return { stop: to('stop'), resume: to('resume'), send, refused, client, get, bar, runId };
}

/** Held, the shortcut speaks; tapped, it opens typing, or stops a run. Escape backs out one step. */
function shortcutOf({ get, bar, send, stop }: Hands): Pick<Island, 'press' | 'release' | 'escape'> {
  return {
    press: (at) => {
      // A press while a card waits gives the card the keyboard.
      if (asking(get().run)) return bar({ answering: true, typing: null });
      const typing = get().bar.typing !== null;
      bar({
        held: { at, during: going(get().run), typing },
        typing: null,
        quiet: false,
        refused: false,
      });
      send({ command: 'speak' });
    },
    release: (at) => {
      const { held } = get().bar;
      if (held === null) return;
      const tap = at - held.at < TAP_MS;
      bar({ held: null });
      send({ command: 'end_speech', keep: !tap });
      if (!tap) return;
      // A tap stops a run, closes an open field, or opens it.
      if (held.during) stop();
      else if (!held.typing) bar({ typing: '', quiet: true });
    },
    escape: () => {
      const { typing, held } = get().bar;
      if (typing !== null) return bar({ typing: null });
      if (held !== null) {
        bar({ held: null });
        return send({ command: 'end_speech', keep: false });
      }
      // A waiting card takes Escape as its own no.
      if (asking(get().run) !== null) return;
      return stop();
    },
  };
}

/** The island's one store: what the engine pushed, and what the shortcut and the person did. */
export function createStore(client: Client, now: () => number) {
  return zustand<Island>()((set, get) => {
    const hands = handsFor(client, set, get);
    const { bar, send } = hands;
    return {
      run: idle,
      bar: { ...resting, opened_ms: now() },
      hear: (message) => {
        if (message.from !== 'run') return;
        const before = get().run;
        const run = reduce(before, message.event, now());
        if (run === before) return;
        const first = before.steps.length === 0 && run.steps.length > 0;
        set({ run });
        // A card that comes under a resting pointer is held as if the pointer had just come onto it.
        const card = holdable(get());
        if (
          card !== null &&
          card !== holdable({ run: before, bar: get().bar }) &&
          get().bar.pointing
        )
          send({ command: 'hold', approval: card, held: true });
        if (asking(run) === null) bar({ answering: false });
        if (run.run !== before.run) bar({ stepped_ms: null });
        else if (first) bar({ stepped_ms: now() });
      },
      ...shortcutOf(hands),
      taken: () => bar({ taken: true }),
      point: (pointing) => {
        const card = holdable(get());
        if (card !== null) send({ command: 'hold', approval: card, held: pointing });
        bar({ pointing });
      },
      refuse: hands.refused,
      act: (act) => actOn(act, hands),
      answer: (card, answer) => {
        const ask = asking(get().run);
        const command = answerFor(ask, hands.runId(), card, answer);
        if (command === null) return;
        send(command);
        // The shell takes the keyboard back with every answer; a card behind waits for its own press.
        bar({ answering: false });
        if (ask?.kind === 'unknown') set({ run: answered(get().run, ask.step) });
      },
      words: (words) => bar({ typing: words }),
      start: () => {
        const instruction = get().bar.typing?.trim();
        if (!instruction) return;
        bar({ typing: null, quiet: false });
        send({ command: 'start', instruction });
      },
    };
  });
}
