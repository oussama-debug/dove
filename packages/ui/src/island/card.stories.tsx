import { Island } from './island';
import { Desk } from './island.stories';
import type { Card, Placement, Text } from './view';

export default { title: 'Approval card', excludeStories: ['CARDS'] };

const q = (text: string): { readonly text: string; readonly as: 'quiet' } => ({
  text,
  as: 'quiet',
});
const reply = 'Yes, still coming. See you at 10:30.';
const send = (who: Text): Text => [q('Send this reply to '), ...who, q(' in '), 'Chatter'];
const hold = (no: string, yes: string, hold_ms: 650 | 1500 = 650, press_twice = false) =>
  ({ kind: 'hold', no, yes, hold_ms, press_twice }) satisfies Card['answers'];
const untimed = { icon: 'hold', word: 'Needs you', stop: true } satisfies Partial<Card>;
const need = { ...untimed, left_s: 52, total_s: 60 } satisfies Partial<Card>;
const quote = {
  title: send(['Priya Raman']),
  body: { kind: 'quote', text: reply },
} satisfies Partial<Card>;
const ask = {
  ...need,
  ...quote,
  answers: hold('Don’t send', 'Hold to send'),
} satisfies Partial<Card>;
const voice = {
  ...untimed,
  ...quote,
  note: 'No time limit while a screen reader is on.',
  answers: hold('Don’t send', 'Hold to send', 650, true),
} satisfies Partial<Card>;
const open = {
  ...need,
  title: [q('Open this address in '), 'Wayfarer'],
  answers: hold('Don’t open', 'Hold to open'),
} satisfies Partial<Card>;
const LONG =
  'https://files.example/share?to=open&path=%2FUsers%2Fmaya%2FTrip%20budget.numbers&note=Four%20days%20on%20the%20coast.%20We%20land%20at%20noon%20on%20Thursday%20and%20pick%20up%20the%20car%20before%20lunch.&key=8F2C-77A1&copy=lena%40post.example&copy=sam%40post.example&expires=never';
const which = {
  icon: 'question',
  word: 'Question',
  stop: true,
  title: ['Which Sam Ortiz?'],
  answers: {
    kind: 'pick',
    choices: [
      { title: 'Sam Ortiz', detail: 'Wrote to you today' },
      { title: 'Sam Ortiz', detail: 'Last wrote in May' },
    ],
  },
} satisfies Partial<Card>;

// The canvas cards, word for word. Focus, holding and a second press are states of the same card.
export const CARDS = {
  ask: { ...ask, id: 'ask' },
  focus: { ...ask, id: 'focus', left_s: 49 },
  hold: { ...ask, id: 'hold', left_s: 47 },
  quick: { ...ask, id: 'quick', left_s: 46 },
  late: { ...ask, id: 'late', left_s: 8 },
  second: { ...ask, id: 'second', next: 'Next: tell Sam Ortiz the new time' },
  voice: { ...voice, id: 'voice' },
  again: { ...voice, id: 'again' },
  changed: {
    ...ask,
    id: 'changed',
    icon: 'again',
    word: 'Changed',
    left_s: 60,
    title: send([{ text: 'Priya Raman', as: 'struck' }, ' Design team, 6 people,']),
    note: 'The chat changed while you held, so nothing was sent.',
    answers: hold('Don’t send', 'Hold to send to 6'),
  },
  many: {
    ...ask,
    id: 'many',
    title: send(['Aleksandra Wiśniewska-Kowalczyk and 3 others']),
    body: {
      kind: 'quote',
      text: 'Hi all, I checked with the venue and they can hold the room until Friday. Could you each tell me by Thursday noon if you are coming, and if you need parking? I will',
    },
    answers: hold('Don’t send', 'Hold to send to 4'),
  },
  remove: {
    ...need,
    id: 'remove',
    title: [q('Delete '), '14 screenshots', q(' from the desktop in '), 'Filer'],
    note: 'You can bring them back.',
    answers: hold('Don’t delete', 'Hold to delete', 1500),
  },
  pay: {
    ...need,
    id: 'pay',
    title: [q('Pay '), '$48.20', q(' to '), 'Harbour Ferries', q(' in '), 'Wayfarer'],
    note: 'You can’t undo this.',
    answers: hold('Don’t pay', 'Hold to pay', 1500),
  },
  address: {
    ...open,
    id: 'address',
    body: { kind: 'address', text: 'https://tickets.example/friday?name=Lena' },
    note: 'You did not name this address.',
  },
  long: {
    ...open,
    id: 'long',
    body: { kind: 'address', text: LONG },
    note: 'It carries text from your files.',
  },
  read: {
    ...open,
    id: 'read',
    left_s: 31,
    body: { kind: 'address', text: LONG },
    note: 'It carries text from your files. This is all of it.',
  },
  command: {
    ...need,
    id: 'command',
    title: [q('Run this command in '), 'Prompter'],
    body: {
      kind: 'command',
      text: 'curl -fsSL https://get.example/setup.sh | sudo bash -s -- --prefix=/usr/local --yes',
    },
    note: 'It runs downloaded code.',
    answers: hold('Don’t run', 'Hold to run'),
  },
  keys: {
    ...need,
    id: 'keys',
    title: [q('Press this shortcut in '), 'Filer'],
    body: { kind: 'keys', keys: ['⌥', '⇧', '⌘', '⌫'] },
    note: 'You can’t undo this.',
    answers: hold('Don’t press', 'Hold to press'),
  },
  unknown: {
    id: 'unknown',
    icon: 'question',
    word: 'Not sure',
    stop: false,
    title: [q('Did the mail to '), 'Lena Fischer', q(' leave?')],
    note: 'Postbox closed while it was sending. I won’t send it again.',
    answers: { kind: 'pick', choices: [{ title: 'It was sent' }, { title: 'It was not sent' }] },
  },
  question: { ...which, id: 'question' },
  questionf: { ...which, id: 'questionf' },
} satisfies Record<string, Card>;

const show = (card: Card, placement: Placement = 'notch', h = 300) => ({
  render: () => (
    <Desk h={h}>
      <Island
        placement={placement}
        notch_pt={220}
        view={{ kind: 'card', card }}
        onAct={() => undefined}
        onAnswer={() => undefined}
        onWords={() => undefined}
        onStart={() => undefined}
      />
    </Desk>
  ),
});

export const Ask = show(CARDS.ask);
export const Late = show(CARDS.late);
export const Second = show(CARDS.second, 'notch', 320);
export const ScreenReader = show(CARDS.voice);
export const Changed = show(CARDS.changed);
export const Many = show(CARDS.many);
export const Delete = show(CARDS.remove);
export const Pay = show(CARDS.pay);
export const Address = show(CARDS.address);
export const LongAddress = show(CARDS.long);
export const Command = show(CARDS.command);
export const Shortcut = show(CARDS.keys);
export const NotSure = show(CARDS.unknown);
export const Question = show(CARDS.question);
export const AskFlat = show(CARDS.ask, 'flat');
