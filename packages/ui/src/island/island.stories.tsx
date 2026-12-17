import { useState, type ReactNode } from 'react';
import { Island } from './island';
import type { IslandView, Line, Placement } from './view';

export default { title: 'Island', excludeStories: ['LINES', 'Desk'] };

const run = { stop: true, folded: false };
const still = { stop: false, folded: false };
const voice = [7, 13, 16, 10, 6].map((v) => v / 16);
const q = (text: string): { readonly text: string; readonly as: 'quiet' } => ({
  text,
  as: 'quiet',
});

// The canvas lines, word for word. Typing is a view of its own.
export const LINES = {
  welcome: {
    ...still,
    icon: 'typing',
    word: 'dove',
    tone: 'agent',
    light: 'full',
    text: ['Hold ⌥Space and say a task'],
    hint: 'or tap it to type',
  },
  pressed: {
    heard: true,
    ...still,
    icon: 'microphone',
    word: 'Listening',
    tone: 'agent',
    light: 'full',
    text: [q('Speak now, or let go to type')],
    levels: [0.25, 0.25, 0.25, 0.25, 0.25],
  },
  listening: {
    heard: true,
    ...still,
    icon: 'microphone',
    word: 'Listening',
    tone: 'agent',
    light: 'full',
    text: ['Tell Priya I’m still ', q('coming')],
    levels: voice,
    hint: 'Let go to start',
  },
  ready: {
    heard: true,
    ...still,
    icon: 'microphone',
    word: 'Listening',
    tone: 'agent',
    light: 'full',
    text: ['Tell Priya I’m still coming, ', q('see you at')],
    value: 'Reading',
    levels: voice,
    hint: 'Let go to start',
  },
  live: {
    heard: true,
    ...still,
    icon: 'microphone',
    word: 'Live voice',
    tone: 'agent',
    light: 'full',
    text: ['Tell Priya I’m still ', q('coming')],
    value: 'To Lumen',
    levels: [0.5, 1, 0.75, 0.44],
    hint: 'Let go to start',
  },
  unclear: {
    ...still,
    icon: 'microphone',
    word: 'Not clear',
    tone: 'agent',
    light: 'low',
    text: ['“Tell pre uh” was not clear. Say it again'],
    action: { act: 'fix_words', label: 'Fix it' },
  },
  working: {
    ...run,
    icon: 'pointer',
    word: 'Working',
    tone: 'agent',
    light: 'thin',
    text: ['Writing your reply to Priya'],
  },
  longwork: {
    ...run,
    icon: 'pointer',
    word: 'Working',
    tone: 'agent',
    light: 'thin',
    text: ['Looking for the invoice from the printer in Downloads and Documents'],
  },
  adding: {
    heard: true,
    ...run,
    icon: 'microphone',
    word: 'Listening',
    tone: 'agent',
    light: 'full',
    text: ['Make it ', q('half past')],
    levels: voice,
  },
  corrected: {
    ...run,
    icon: 'edit',
    word: 'Updated',
    tone: 'agent',
    light: 'thin',
    text: ['See you at ', { text: '10', as: 'struck' }, ' 10:30'],
  },
  retry: {
    ...run,
    icon: 'again',
    word: 'Moved',
    tone: 'agent',
    light: 'thin',
    text: ['Priya’s chat moved. Finding it again'],
  },
  noeffect: {
    ...run,
    icon: 'pointer',
    word: 'Working',
    tone: 'agent',
    light: 'thin',
    text: ['Nothing changed. Trying another way'],
  },
  slow: {
    ...run,
    icon: 'clock',
    word: 'Waiting',
    tone: 'agent',
    light: 'thin',
    text: ['Slow answer, 18 s so far. Usually about 3 s'],
  },
  showing: {
    ...run,
    icon: 'showing',
    word: 'Showing',
    tone: 'agent',
    light: 'off',
    text: ['Click Priya’s chat to open it'],
  },
  paused: {
    ...run,
    icon: 'pause',
    word: 'Paused',
    tone: 'rest',
    light: 'thin',
    text: ['Waiting before the next step'],
    action: { act: 'carry_on', label: 'Carry on' },
  },
  takeover: {
    ...run,
    icon: 'mouse',
    word: 'Paused',
    tone: 'rest',
    light: 'off',
    text: ['You have control'],
    action: { act: 'carry_on', label: 'Carry on' },
  },
  offline: {
    ...run,
    icon: 'offline',
    word: 'Offline',
    tone: 'rest',
    light: 'thin',
    text: ['No internet. I carry on when it is back'],
  },
  offstart: {
    ...still,
    icon: 'offline',
    word: 'Offline',
    tone: 'rest',
    light: 'thin',
    text: ['No internet. Your words are kept'],
    action: { act: 'try_again', label: 'Try again' },
  },
  perm: {
    ...still,
    icon: 'lock',
    word: 'Can’t see',
    tone: 'need',
    light: 'full',
    text: ['Screen Recording is off'],
    action: { act: 'turn_on', label: 'Turn it on' },
  },
  permstart: {
    ...still,
    icon: 'lock',
    word: 'Can’t start',
    tone: 'need',
    light: 'full',
    text: ['Input Monitoring is off'],
    action: { act: 'turn_on', label: 'Turn it on' },
  },
  permlater: {
    ...run,
    icon: 'lock',
    word: 'Paused',
    tone: 'need',
    light: 'full',
    text: ['Accessibility was turned off'],
    action: { act: 'turn_on', label: 'Turn it on' },
  },
  allowed: {
    ...run,
    icon: 'done',
    word: 'Allowed',
    tone: 'agent',
    light: 'thin',
    text: ['Sending your reply to Priya Raman'],
  },
  stopped: {
    ...still,
    icon: 'stop',
    word: 'Stopped',
    tone: 'rest',
    light: 'off',
    text: ['Nothing was sent. Your words are in the field'],
  },
  done: {
    ...still,
    icon: 'done',
    word: 'Done',
    tone: 'done',
    light: 'full',
    text: ['Sent. It is in the chat.'],
    value: '12 s',
    action: { act: 'show', label: 'Show it' },
  },
  unseen: {
    ...still,
    icon: 'done',
    word: 'Sent',
    tone: 'rest',
    light: 'thin',
    text: ['Sent from Postbox. I could not see whether it left the outbox.'],
    value: 'Not checked',
    action: { act: 'open_app', label: 'Open Postbox' },
  },
  error: {
    ...still,
    icon: 'failed',
    word: 'Failed',
    tone: 'bad',
    light: 'full',
    text: ['Chatter quit before Send was pressed'],
    action: { act: 'try_again', label: 'Try again' },
  },
  denied: {
    ...still,
    icon: 'cancel',
    word: 'Not sent',
    tone: 'rest',
    light: 'thin',
    text: ['You said no. Nothing was sent to Priya'],
  },
  expired: {
    ...run,
    icon: 'clock',
    word: 'Timed out',
    tone: 'rest',
    light: 'thin',
    text: ['No answer, so nothing was sent'],
    action: { act: 'ask_again', label: 'Ask again' },
  },
} satisfies Record<string, Line>;
const folded: Line = { ...LINES.working, folded: true };

/** A strip of desktop, as on the canvas boards. */
export function Desk({ children, h = 190 }: { readonly children: ReactNode; readonly h?: number }) {
  return (
    <div
      className="relative w-[528px] overflow-hidden rounded-xl bg-[linear-gradient(160deg,#eef1f5,#c5cfdc)] in-data-[theme=dark]:bg-[linear-gradient(160deg,#262c3a,#0c0e14)]"
      style={{ height: h }}
    >
      {children}
    </div>
  );
}

const show = (view: IslandView, placement: Placement = 'notch', h?: number) => ({
  render: () => (
    <Desk {...(h === undefined ? {} : { h })}>
      <Island
        placement={placement}
        notch_pt={220}
        view={view}
        onAct={() => undefined}
        onAnswer={() => undefined}
        onWords={() => undefined}
        onStart={() => undefined}
      />
    </Desk>
  ),
});

export const Idle = show({ kind: 'idle' }, 'notch', 60);
export const IdleFlat = show({ kind: 'idle' }, 'flat', 60);

// The resting light on a white menu bar and on a black one: the notch's edge shows on both.
const bars = [
  ['white', '#f6f6f6'],
  ['black', '#000'],
] as const;
export const RestLight = {
  render: () => (
    <div className="flex flex-col gap-3">
      {bars.map(([name, bar]) => (
        <div
          key={name}
          className="relative h-[60px] w-[528px] overflow-hidden rounded-xl"
          style={{ background: `linear-gradient(${bar} 0 32px, #c5cfdc 32px)` }}
        >
          <Island
            placement="notch"
            notch_pt={220}
            view={{ kind: 'idle' }}
            onAct={() => undefined}
            onAnswer={() => undefined}
            onWords={() => undefined}
            onStart={() => undefined}
          />
        </div>
      ))}
    </div>
  ),
};
export const Hover = show({ kind: 'hover', keys: '⌥Space', welcome: false }, 'notch', 80);
export const Welcome = show({ kind: 'hover', keys: '⌥Space', welcome: true }, 'notch', 150);
export const WelcomeFlat = show({ kind: 'hover', keys: '⌥Space', welcome: true }, 'flat', 130);
export const Listening = show({ kind: 'line', line: LINES.listening });
export const Live = show({ kind: 'line', line: LINES.live });
export const Working = show({ kind: 'line', line: LINES.working });
export const Folded = show({ kind: 'line', line: folded }, 'notch', 90);
export const FoldedFlat = show({ kind: 'line', line: folded }, 'flat', 90);
export const Pill = show({ kind: 'line', line: folded }, 'full_screen', 90);
export const Corrected = show({ kind: 'line', line: LINES.corrected });
export const Paused = show({ kind: 'line', line: LINES.takeover });
export const Permission = show({ kind: 'line', line: LINES.perm });
export const Done = show({ kind: 'line', line: LINES.done });
export const Failed = show({ kind: 'line', line: LINES.error });
export const Stopped = show({ kind: 'line', line: LINES.stopped });
export const OpenFlat = show({ kind: 'line', line: LINES.working }, 'flat');

function Typed() {
  const [words, setWords] = useState('Tell Priya I’m still coming');
  return (
    <Desk>
      <Island
        placement="notch"
        notch_pt={220}
        view={{ kind: 'typing', words }}
        onAct={() => undefined}
        onAnswer={() => undefined}
        onWords={setWords}
        onStart={() => undefined}
      />
    </Desk>
  );
}

export const Typing = { render: () => <Typed /> };
