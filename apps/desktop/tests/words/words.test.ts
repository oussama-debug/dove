import type {
  Act,
  Action,
  Approval,
  Failure,
  PauseReason,
  Place,
  RetryReason,
  Target,
} from '@dove/contract';
import type { Line, Text } from '@dove/ui/island';
import { describe, expect, test } from 'vitest';
import { approvalCard, questionCard, unknownCard } from '#desktop/words/card.js';
import { failureLine, finishedLine, pauseLine, retryLine, stepText } from '#desktop/words/line.js';

const plain = (text: Text) =>
  text.map((part) => (typeof part === 'string' ? part : part.text)).join('');
const app = { id: 'org.example.jotter', name: 'Jotter' };
const target: Target = {
  role: 'button',
  label: 'New Note',
  bounds: { x_pt: 0, y_pt: 0, width_pt: 10, height_pt: 10 },
};
const place: Place = { app, window: 1, target, around: [] };

// One row for each kind, so a new kind does not compile without its words.
const failures = {
  permission_missing: { kind: 'permission_missing', permission: 'accessibility' },
  key_needed: { kind: 'key_needed', provider: 'none' },
  provider_unreachable: { kind: 'provider_unreachable', provider: 'none' },
  offline: { kind: 'offline' },
  speech_not_understood: { kind: 'speech_not_understood', heard: 'new nut' },
  nothing_heard: { kind: 'nothing_heard', heard_words_before: false },
  speech_model_missing: { kind: 'speech_model_missing' },
  speech_unavailable: { kind: 'speech_unavailable' },
  speech_turned_off: { kind: 'speech_turned_off' },
  app_closed: { kind: 'app_closed', app },
  display_gone: { kind: 'display_gone' },
  history_unreadable: { kind: 'history_unreadable' },
  unexpected: { kind: 'unexpected' },
} satisfies { [K in Failure['kind']]: Extract<Failure, { kind: K }> };

const pauses = {
  person_paused: { kind: 'person_paused' },
  person_took_over: { kind: 'person_took_over' },
  own_window_has_keyboard: { kind: 'own_window_has_keyboard' },
  secure_typing: { kind: 'secure_typing' },
  listener_off: { kind: 'listener_off' },
  one_time_code: { kind: 'one_time_code' },
  offline: { kind: 'offline' },
  approval_expired: { kind: 'approval_expired' },
  permission_off: { kind: 'permission_off', permission: 'input_monitoring' },
} satisfies { [K in PauseReason['kind']]: Extract<PauseReason, { kind: K }> };

const actions = {
  move: { kind: 'move', to: { x_pt: 1, y_pt: 1 } },
  click: { kind: 'click', target },
  type: { kind: 'type', target, characters: 9 },
  key_press: { kind: 'key_press', target, key: 'return' },
  shortcut: {
    kind: 'shortcut',
    keys: { modifiers: { command: true, option: false, control: false, shift: false }, key: 'n' },
  },
  drag: { kind: 'drag', from: { x_pt: 1, y_pt: 1 }, to: { x_pt: 2, y_pt: 2 } },
  scroll: { kind: 'scroll', target },
  open_address: { kind: 'open_address', target, characters: 20 },
  open_app: { kind: 'open_app', app },
} satisfies { [K in Action['kind']]: Extract<Action, { kind: K }> };

const acts = {
  send: { kind: 'send', place, to: 'Sam Ortiz', words: 'On my way' },
  delete: { kind: 'delete', place, what: '3 notes' },
  pay: { kind: 'pay', place, amount: '$4', to: 'Ferries' },
  install: { kind: 'install', place, command: 'brew install x' },
  open_address: { kind: 'open_address', place, address: 'https://a.example' },
  shortcut: {
    kind: 'shortcut',
    place,
    keys: {
      modifiers: { command: true, option: true, control: false, shift: false },
      key: 'delete',
    },
  },
  provider_safety_check: {
    kind: 'provider_safety_check',
    code: 'c',
    message: 'Check this page first',
  },
  unknown: { kind: 'unknown', place },
} satisfies { [K in Act['kind']]: Extract<Act, { kind: K }> };

const said = (line: Line) => [line.word, plain(line.text)].join(' ');
const approval = (act: Act, more: Partial<Approval> = {}): Approval => ({
  id: 'a1',
  asked_at_unix_s: 100,
  act,
  ...more,
});

describe('every kind has its words', () => {
  test.each(Object.values(failures))('failure $kind', (failure) => {
    expect(said(failureLine(failure)).trim().length).toBeGreaterThan(8);
  });
  test.each(Object.values(pauses))('pause $kind', (reason) => {
    expect(pauseLine(reason).stop).toBe(true);
  });
  test.each(['moved', 'gone', 'several_matches', 'no_effect'] satisfies RetryReason[])(
    'retry %s',
    (reason) => {
      expect(retryLine(reason).stop).toBe(true);
    },
  );
  test.each(Object.values(actions))('step $kind', (action) => {
    expect(plain(stepText(action)).length).toBeGreaterThan(5);
  });
  test.each(Object.values(acts))('approval of $kind', (act) => {
    const card = approvalCard(approval(act), 100, false);
    expect(card.answers.kind).toBe('hold');
    expect(plain(card.title).length).toBeGreaterThan(5);
  });
});

describe('failures', () => {
  test('a sentence that is not a command says so, with two that work', () => {
    expect(plain(failureLine(failures.key_needed).text)).toBe(
      'I don’t know that command yet. Try “open” and an app’s name, or “new note”',
    );
  });

  test('nothing heard names the microphone, and offers to check it, until words were heard once', () => {
    const first = failureLine(failures.nothing_heard);
    const later = failureLine({ kind: 'nothing_heard', heard_words_before: true });
    expect(plain(first.text)).toContain('microphone');
    expect(first.action?.act).toBe('turn_on');
    expect(plain(later.text)).not.toContain('microphone');
    expect(later.action).toBeUndefined();
  });

  test('words that were not clear are quoted back', () => {
    expect(plain(failureLine(failures.speech_not_understood).text)).toBe(
      '“new nut” was not clear. Say it again',
    );
  });
});

describe('done', () => {
  test('is done, ticked and green only when the result was seen', () => {
    const seen = finishedLine('Made a note', { kind: 'seen', what: 'It is in Jotter' }, 2);
    expect([seen.word, seen.icon, seen.tone, seen.light]).toEqual(['Done', 'done', 'done', 'full']);
  });

  test('a step not done says so, with the failed icon and its reason', () => {
    const line = finishedLine(
      'Made a note',
      { kind: 'not_done', why: 'Jotter did not open', reason: 'missed' },
      2,
    );
    expect([line.word, line.icon, line.tone]).toEqual(['Not done', 'failed', 'rest']);
    expect(plain(line.text)).toBe('Made a note. Jotter did not open');
    expect(line.value).toBeUndefined();
  });

  test('a result not seen says it was not checked, with the unknown icon and its reason', () => {
    const line = finishedLine('Made a note', { kind: 'not_seen', why: 'Jotter is hidden' }, 2);
    expect([line.word, line.icon, line.tone]).toEqual(['Not checked', 'question', 'rest']);
    expect(plain(line.text)).toBe('Made a note. Jotter is hidden');
    expect(line.value).toBeUndefined();
  });
});

describe('speech missing', () => {
  test('names no app or vendor', () => {
    expect(plain(failureLine(failures.speech_model_missing).text)).toBe(
      'Speech for English is not on this computer yet',
    );
    expect(plain(failureLine(failures.speech_unavailable).text)).toBe(
      'This computer can’t turn speech into words right now',
    );
  });

  test('speech turned off says where, with a button to the page', () => {
    const line = failureLine(failures.speech_turned_off);
    expect([line.word, plain(line.text), line.action]).toEqual([
      'Can’t listen',
      'Speech is turned off in the system settings',
      { act: 'turn_on', label: 'Turn it on' },
    ]);
  });
});

describe('cards', () => {
  test('an approval says how long it waits in all, so its ring drains from there', () => {
    const card = approvalCard(approval(acts.send, { expires_at_unix_s: 160 }), 145, false);
    expect([card.left_s, card.total_s]).toEqual([15, 60]);
  });

  test('an approval asks with what was read on the screen', () => {
    const card = approvalCard(
      approval(acts.send, { people: 6, expires_at_unix_s: 160 }),
      100,
      false,
    );
    expect(plain(card.title)).toBe('Send to Sam Ortiz in Jotter');
    expect(card.body).toEqual({ kind: 'quote', text: 'On my way' });
    expect(card.left_s).toBe(60);
    expect(card.answers).toEqual({
      kind: 'hold',
      no: 'Don’t send',
      yes: 'Hold to send to 6',
      hold_ms: 650,
      press_twice: false,
    });
  });

  test('an approval with nothing more names the button it presses, and the labels near it', () => {
    const mail = { id: 'org.example.post', name: 'Post' };
    const reply: Place = {
      app: mail,
      window: 1,
      target: { ...target, label: 'Reply All' },
      around: ['Reply', 'Forward'],
    };
    const card = approvalCard(
      approval({ kind: 'send', place: reply, words: 'On my way' }),
      0,
      false,
    );
    expect(plain(card.title)).toBe('Press “Reply All” in Post?');
    expect(card.title).toContain('Reply All');
    expect(card.near).toEqual([
      { text: 'near ', as: 'quiet' },
      'Reply',
      { text: ', ', as: 'quiet' },
      'Forward',
    ]);
    expect(card.body).toEqual({ kind: 'quote', text: 'On my way' });
    const gone = approvalCard(
      approval({ kind: 'delete', place: { ...reply, around: [] } }),
      0,
      false,
    );
    expect(plain(gone.title)).toBe('Press “Reply All” in Post?');
    expect(gone.near).toBeUndefined();
    expect(plain(approvalCard(approval(acts.delete), 0, false).title)).toBe(
      'Delete 3 notes in Jotter',
    );
  });

  test('deleting and paying hold longer', () => {
    expect(approvalCard(approval(acts.delete), 0, false).answers).toMatchObject({ hold_ms: 1500 });
    expect(approvalCard(approval(acts.pay), 0, false).answers).toMatchObject({ hold_ms: 1500 });
  });

  test('a shortcut shows its keys', () => {
    expect(approvalCard(approval(acts.shortcut), 0, false).body).toEqual({
      kind: 'keys',
      keys: ['⌥', '⌘', 'delete'],
    });
  });

  test('a question offers its choices', () => {
    const card = questionCard({
      id: 'q1',
      text: 'Which Jotter?',
      choices: ['Jotter', 'Jotter and Tasks'],
    });
    expect(card.answers).toEqual({
      kind: 'pick',
      choices: [{ title: 'Jotter' }, { title: 'Jotter and Tasks' }],
    });
  });

  test('an unknown result asks what happened, and promises no second try', () => {
    const card = unknownCard(3, actions.click);
    expect(plain(card.title)).toBe('Did pressing New Note work?');
    expect(card.note).toContain('won’t do it again');
  });

  test('an unknown result asks in plain words for every action', () => {
    const asked = Object.values(actions).map((action) => plain(unknownCard(3, action).title));
    expect(asked).toEqual([
      'Did moving the pointer work?',
      'Did pressing New Note work?',
      'Did typing 9 characters work?',
      'Did pressing Return work?',
      'Did the shortcut work?',
      'Did dragging work?',
      'Did scrolling work?',
      'Did the address open?',
      `Did ${app.name} open?`,
    ]);
  });
});
