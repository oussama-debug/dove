import type {
  Act,
  Action,
  Approval,
  KeyChord,
  Place,
  Question,
  RunEvent,
  StepId,
  Warning,
} from '@dove/contract';
import type { Card, Text } from '@dove/ui/island';
import { q } from './line.js';

const need: Pick<Card, 'icon' | 'word' | 'stop'> = {
  icon: 'hold',
  word: 'Needs you',
  stop: true,
};

const keysOf = ({ modifiers, key }: KeyChord) => [
  ...(modifiers.control ? ['⌃'] : []),
  ...(modifiers.option ? ['⌥'] : []),
  ...(modifiers.shift ? ['⇧'] : []),
  ...(modifiers.command ? ['⌘'] : []),
  key.length === 1 ? key.toUpperCase() : key.replaceAll('_', ' '),
];

const warned = {
  address_not_named: 'You did not name this address.',
  carries_file_text: 'It carries text from your files.',
  runs_downloaded_code: 'It runs downloaded code.',
} satisfies Record<Warning, string>;

type Asked = Pick<Card, 'title' | 'near' | 'body'> & {
  readonly verb: string;
  readonly slow: boolean;
};

const hold = (no: string, yes: string, slow: boolean, press_twice: boolean): Card['answers'] => ({
  kind: 'hold',
  no,
  yes,
  hold_ms: slow ? 1500 : 650,
  press_twice,
});

type Lasting = Extract<Act, { kind: 'send' | 'delete' | 'pay' }>;

/** The button's own label as the title, and the labels read around it under the title; screen text stays unquieted. */
function pressed({ app, target, around }: Place, fallback: Text): Pick<Card, 'title' | 'near'> {
  if (!target.label) return { title: fallback };
  const near: Text = around.flatMap((label, i) => (i === 0 ? [label] : [q(', '), label]));
  return {
    title: [q('Press “'), target.label, q('” in '), app.name, q('?')],
    ...(around.length > 0 ? { near: [q('near '), ...near] } : {}),
  };
}

/** Acts that leave something behind in another app. */
function lasting(act: Lasting): Asked {
  switch (act.kind) {
    case 'send':
      return {
        ...(act.to
          ? { title: [q('Send to '), act.to, q(' in '), act.place.app.name] }
          : pressed(act.place, [q('Send this in '), act.place.app.name])),
        ...(act.words ? { body: { kind: 'quote', text: act.words } } : {}),
        verb: 'send',
        slow: false,
      };
    case 'delete':
      return {
        ...(act.what
          ? { title: [q('Delete '), act.what, q(' in '), act.place.app.name] }
          : pressed(act.place, [q('Delete this in '), act.place.app.name])),
        verb: 'delete',
        slow: true,
      };
    case 'pay': {
      const title: Text = [
        q('Pay '),
        ...(act.amount ? [act.amount] : []),
        ...(act.to ? [q(' to '), act.to] : []),
        q(' in '),
        act.place.app.name,
      ];
      return {
        ...(act.amount || act.to ? { title } : pressed(act.place, title)),
        verb: 'pay',
        slow: true,
      };
    }
    default:
      act satisfies never;
      throw new Error('unreachable');
  }
}

/** What the approval asks, from what dove read on the screen; missing parts are left out. */
function asked(act: Act): Asked {
  switch (act.kind) {
    case 'send':
    case 'delete':
    case 'pay':
      return lasting(act);
    case 'install':
      return {
        title: [q('Run this command in '), act.place.app.name],
        body: { kind: 'command', text: act.command },
        verb: 'run',
        slow: false,
      };
    case 'open_address':
      return {
        title: [q('Open this address in '), act.place.app.name],
        body: { kind: 'address', text: act.address },
        verb: 'open',
        slow: false,
      };
    case 'shortcut':
      return {
        title: [q('Press this shortcut in '), act.place.app.name],
        body: { kind: 'keys', keys: keysOf(act.keys) },
        verb: 'press',
        slow: false,
      };
    case 'provider_safety_check':
      return { title: [act.message], verb: 'go on', slow: false };
    case 'unknown':
      return {
        ...pressed(act.place, [q('Press a button it can’t read in '), act.place.app.name]),
        verb: 'press',
        slow: false,
      };
    default:
      act satisfies never;
      throw new Error('unreachable');
  }
}

const noteOf = ({ warning, can_undo }: Approval) =>
  warning
    ? warned[warning]
    : can_undo === false
      ? 'You can’t undo this.'
      : can_undo
        ? 'You can undo this.'
        : undefined;

type Timed = Extract<RunEvent, { event: 'approval_timed' }>;

// The time left runs to the engine's newest deadline for this card, and stands at `held_s` while it
// is held, until that deadline comes nearer. The ring drains from the time it was first given.
function timeOf(approval: Approval, now_unix_s: number, timed: Timed | null) {
  const end = approval.expires_at_unix_s;
  if (end === undefined || end === null) return {};
  const ours = timed?.approval === approval.id ? timed : null;
  const left = Math.min(ours?.held_s ?? Infinity, (ours?.expires_at_unix_s ?? end) - now_unix_s);
  return {
    left_s: Math.max(0, Math.round(left)),
    total_s: Math.max(0, end - approval.asked_at_unix_s),
  };
}

export function approvalCard(
  approval: Approval,
  now_unix_s: number,
  press_twice: boolean,
  timed: Timed | null = null,
): Card {
  const { verb, slow, ...words } = asked(approval.act);
  const many = approval.people && approval.people > 1 ? ` to ${approval.people}` : '';
  const note = noteOf(approval);
  return {
    ...need,
    ...words,
    id: approval.id,
    ...(note ? { note } : {}),
    ...timeOf(approval, now_unix_s, timed),
    answers: hold(`Don’t ${verb}`, `Hold to ${verb}${many}`, slow, press_twice),
  };
}

export const questionCard = (question: Question): Card => ({
  id: question.id,
  icon: 'question',
  word: 'Question',
  stop: true,
  title: [question.text],
  answers: { kind: 'pick', choices: question.choices.map((title) => ({ title })) },
});

export const UNKNOWN_CHOICES: readonly string[] = ['It happened', 'It did not happen'];

/** "return" reads "Return", "forward_delete" reads "Forward Delete". */
const keyName = (key: string): string =>
  key.replaceAll('_', ' ').replace(/(^|\s)\S/g, (first) => first.toUpperCase());

/** Whether an action worked, asked in plain words. */
function workedText(action: Action): Text {
  switch (action.kind) {
    case 'open_app':
      return [q('Did '), action.app.name, q(' open?')];
    case 'click':
      return action.target.label
        ? [q('Did pressing '), action.target.label, q(' work?')]
        : [q('Did pressing the button work?')];
    case 'type':
      return [
        q(`Did typing ${action.characters} character${action.characters === 1 ? '' : 's'} work?`),
      ];
    case 'key_press':
      return [q('Did pressing '), keyName(action.key), q(' work?')];
    case 'shortcut':
      return [q('Did the shortcut work?')];
    case 'scroll':
      return [q('Did scrolling work?')];
    case 'open_address':
      return [q('Did the address open?')];
    case 'drag':
      return [q('Did dragging work?')];
    case 'move':
      return [q('Did moving the pointer work?')];
    default:
      action satisfies never;
      throw new Error('unreachable');
  }
}

/** A step whose result could not be seen. It is never done again; the person says what happened. */
export const unknownCard = (step: StepId, action: Action): Card => ({
  id: `step-${step}`,
  icon: 'question',
  word: 'Not sure',
  stop: true,
  title: workedText(action),
  note: 'I could not see the result. I won’t do it again.',
  answers: { kind: 'pick', choices: UNKNOWN_CHOICES.map((title) => ({ title })) },
});
