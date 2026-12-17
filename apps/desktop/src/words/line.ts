import type { Action, Check, Failure, PauseReason, Permission, RetryReason } from '@dove/contract';
import type { Line, Text } from '@dove/ui/island';

export const q = (text: string): { readonly text: string; readonly as: 'quiet' } => ({
  text,
  as: 'quiet',
});
const run = { stop: true, folded: false };
const still = { stop: false, folded: false };

export const permissionName = {
  screen_recording: 'Screen Recording',
  accessibility: 'Accessibility',
  input_monitoring: 'Input Monitoring',
  microphone: 'Microphone',
  speech_recognition: 'Speech Recognition',
} satisfies Record<Permission, string>;

/** What a step does, in a few words, from what the engine read on the screen. */
export function stepText(action: Action): Text {
  switch (action.kind) {
    case 'open_app':
      return ['Opening ', action.app.name];
    case 'click':
      return action.target.label ? ['Pressing ', action.target.label] : ['Pressing a button'];
    case 'type':
      return [`Typing ${action.characters} characters`];
    case 'key_press':
      return ['Pressing ', action.key.replaceAll('_', ' ')];
    case 'shortcut':
      return ['Pressing a shortcut'];
    case 'scroll':
      return ['Scrolling'];
    case 'open_address':
      return ['Opening an address'];
    case 'drag':
      return ['Dragging'];
    case 'move':
      return ['Moving the pointer'];
    default:
      action satisfies never;
      throw new Error('unreachable');
  }
}

export const working = (text: Text, folded: boolean): Line => ({
  ...run,
  folded,
  icon: 'pointer',
  word: 'Working',
  tone: 'agent',
  light: 'thin',
  text,
});

export const retried = {
  moved: { icon: 'again', word: 'Moved', text: 'It moved. Finding it again' },
  gone: { icon: 'again', word: 'Gone', text: 'It is gone. Looking again' },
  several_matches: {
    icon: 'again',
    word: 'Several',
    text: 'More than one matches. Looking again',
  },
  no_effect: { icon: 'pointer', word: 'Working', text: 'Nothing changed. Trying another way' },
} satisfies Record<RetryReason, { icon: Line['icon']; word: string; text: string }>;

export const retryLine = (reason: RetryReason): Line => ({
  ...working([retried[reason].text], false),
  icon: retried[reason].icon,
  word: retried[reason].word,
});

/** Held, before any word: the island shows at once. */
export const pressed = (during: boolean): Line => ({
  ...(during ? run : still),
  icon: 'microphone',
  word: 'Listening',
  tone: 'agent',
  light: 'full',
  text: [q('Speak now, or let go to type')],
});

/** Words as they are heard. The last word is grey until the sentence is final. */
export function heard(words: string, during: boolean): Line {
  const cut = words.lastIndexOf(' ') + 1;
  return {
    ...pressed(during),
    text: [words.slice(0, cut), q(words.slice(cut))],
    heard: true,
    hint: 'Let go to start',
  };
}

export const corrected = (replaced: string | null, now: string): Line => ({
  ...working(replaced ? [{ text: replaced, as: 'struck' }, ' ', now] : [now], false),
  icon: 'edit',
  word: 'Updated',
});

export const slow = (so_far_s: number, usual_s: number | null): Line => ({
  ...working(
    [`Slow answer, ${so_far_s} s so far.${usual_s === null ? '' : ` Usually about ${usual_s} s`}`],
    false,
  ),
  icon: 'clock',
  word: 'Waiting',
});

export function pauseLine(reason: PauseReason): Line {
  const paused = (icon: Line['icon'], text: string): Line => ({
    ...run,
    icon,
    word: 'Paused',
    tone: 'rest',
    light: 'thin',
    text: [text],
    action: { act: 'carry_on', label: 'Carry on' },
  });
  switch (reason.kind) {
    case 'person_paused':
      return paused('pause', 'Waiting before the next step');
    case 'person_took_over':
      return { ...paused('mouse', 'You have control'), light: 'off' };
    case 'own_window_has_keyboard':
      return paused('pause', 'dove has the keyboard. Click where you were');
    case 'secure_typing':
      return paused('lock', 'A password field is in use');
    case 'listener_off':
      return paused('pause', 'I can’t notice you taking over');
    case 'one_time_code':
      return paused('lock', 'A one-time code. Type it yourself');
    case 'offline':
      return {
        ...paused('offline', 'No internet. I carry on when it is back'),
        word: 'Offline',
      };
    case 'approval_expired':
      return {
        ...paused('clock', 'No answer, so nothing was done'),
        word: 'Timed out',
        action: { act: 'ask_again', label: 'Ask again' },
      };
    case 'permission_off':
      return {
        ...paused('lock', `${permissionName[reason.permission]} was turned off`),
        tone: 'need',
        light: 'full',
        action: { act: 'turn_on', label: 'Turn it on' },
      };
    default:
      reason satisfies never;
      throw new Error('unreachable');
  }
}

const ended = (icon: Line['icon'], word: string, text: Text): Line => ({
  ...still,
  icon,
  word,
  tone: 'rest',
  light: 'thin',
  text,
});

/** Speech that did not become words. */
function notHeard(
  failure: Extract<Failure, { kind: 'speech_not_understood' | 'nothing_heard' }>,
): Line {
  switch (failure.kind) {
    case 'speech_not_understood':
      return {
        ...ended('microphone', 'Not clear', [
          failure.heard
            ? `“${failure.heard}” was not clear. Say it again`
            : 'That was not clear. Say it again',
        ]),
        light: 'low',
        action: { act: 'fix_words', label: 'Fix it' },
      };
    case 'nothing_heard':
      return failure.heard_words_before
        ? ended('microphone', 'Not heard', ['I heard nothing. Hold ⌥Space and say it again'])
        : {
            ...ended('microphone', 'Not heard', [
              'I heard nothing. ',
              q('The microphone may be off'),
            ]),
            action: { act: 'turn_on', label: 'Check it' },
          };
    default:
      failure satisfies never;
      throw new Error('unreachable');
  }
}

type Unheard = 'speech_model_missing' | 'speech_unavailable' | 'speech_turned_off';

const unheard = {
  speech_model_missing: 'Speech for English is not on this computer yet',
  speech_unavailable: 'This computer can’t turn speech into words right now',
  speech_turned_off: 'Speech is turned off in the system settings',
} satisfies Record<Unheard, string>;

/** Speech that cannot start; only speech turned off in the settings has a page to fix it. */
function cannotListen(kind: Unheard): Line {
  const line = ended('microphone', 'Can’t listen', [unheard[kind]]);
  return kind === 'speech_turned_off'
    ? { ...line, tone: 'need', light: 'full', action: { act: 'turn_on', label: 'Turn it on' } }
    : line;
}

export function failureLine(failure: Failure): Line {
  const failed = (text: Text): Line => ({
    ...ended('failed', 'Failed', text),
    tone: 'bad',
    light: 'full',
  });
  switch (failure.kind) {
    case 'permission_missing':
      return {
        ...ended('lock', 'Can’t start', [`${permissionName[failure.permission]} is off`]),
        tone: 'need',
        light: 'full',
        action: { act: 'turn_on', label: 'Turn it on' },
      };
    case 'key_needed':
      return {
        ...ended('question', 'Not known', ['I don’t know that command yet. ']),
        text: ['I don’t know that command yet. ', q('Try “open” and an app’s name, or “new note”')],
      };
    case 'speech_not_understood':
    case 'nothing_heard':
      return notHeard(failure);
    case 'speech_model_missing':
    case 'speech_unavailable':
    case 'speech_turned_off':
      return cannotListen(failure.kind);
    case 'provider_unreachable':
      return failed(['The model did not answer']);
    case 'offline':
      return {
        ...ended('offline', 'Offline', ['No internet. Your words are kept']),
        action: { act: 'try_again', label: 'Try again' },
      };
    case 'app_closed':
      return {
        ...failed([failure.app.name, ' quit before it was done']),
        action: { act: 'try_again', label: 'Try again' },
      };
    case 'display_gone':
      return failed(['The screen it was on went away']);
    case 'history_unreadable':
      return failed(['Your runs can’t be opened']);
    case 'unexpected':
      return failed(['Something went wrong. Nothing more was done']);
    default:
      failure satisfies never;
      throw new Error('unreachable');
  }
}

/** Done, with its tick and the green light, only when the engine saw the result. */
export function finishedLine(summary: string, check: Check, took_s: number): Line {
  switch (check.kind) {
    case 'seen':
      return {
        ...ended('done', 'Done', [`${summary}. ${check.what}`]),
        tone: 'done',
        light: 'full',
        value: `${took_s} s`,
      };
    case 'not_done':
      return ended('failed', 'Not done', [`${summary}. ${check.why}`]);
    case 'not_seen':
      return ended('question', 'Not checked', [`${summary}. ${check.why}`]);
    default:
      check satisfies never;
      throw new Error('unreachable');
  }
}

export const stoppedLine = (not_done: string | null): Line =>
  ended('stop', 'Stopped', [not_done ?? 'You stopped it']);

export const takenLine: Line = ended('keyboard', 'Taken', ['Another app uses ⌥Space']);
