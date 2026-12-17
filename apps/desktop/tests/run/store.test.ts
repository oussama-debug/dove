import type { Action, AppCommand, Approval, Place, RunCommand, RunEvent } from '@dove/contract';
import { describe, expect, test } from 'vitest';
import type { Client } from '#desktop/client/client.js';
import { createStore, TAP_MS } from '#desktop/run/store.js';
import { asking } from '#desktop/run/view.js';

const run = 'r1';
const app = { id: 'org.example.post', name: 'Post' };
const place: Place = {
  app,
  window: 1,
  target: {
    role: 'button',
    label: 'Send',
    bounds: { x_pt: 0, y_pt: 0, width_pt: 1, height_pt: 1 },
  },
  around: [],
};
const approval = (id: string): Approval => ({
  id,
  asked_at_unix_s: 1,
  act: { kind: 'send', place },
});

function island() {
  const sent: (RunCommand | AppCommand)[] = [];
  const client: Client = {
    run: async (command) => {
      sent.push(command);
    },
    app: async (command) => {
      sent.push(command);
    },
    listen: () => () => undefined,
  };
  const store = createStore(client, () => 0);
  const say = (...events: RunEvent[]) => {
    for (const event of events) store.getState().hear({ from: 'run', event });
  };
  return { store, sent, say, get: () => store.getState() };
}

describe('the shortcut', () => {
  test('held, it listens; let go, it keeps the words', () => {
    const { get, sent } = island();
    get().press(1000);
    get().release(1000 + TAP_MS);
    expect(sent).toEqual([{ command: 'speak' }, { command: 'end_speech', keep: true }]);
    expect(get().bar.typing).toBe(null);
  });

  test('a tap throws the words away and opens typing', () => {
    const { get, sent } = island();
    get().press(1000);
    get().release(1000 + TAP_MS - 1);
    expect(sent).toEqual([{ command: 'speak' }, { command: 'end_speech', keep: false }]);
    expect(get().bar.typing).toBe('');
  });

  test('a tap during a run stops it', () => {
    const { get, sent, say } = island();
    say({ event: 'started', run });
    get().press(1000);
    get().release(1010);
    expect(sent.at(-1)).toEqual({ command: 'stop', run });
  });

  test('a press while a card waits sends nothing and gives the card the keyboard until it goes', () => {
    const { get, sent, say } = island();
    say({ event: 'started', run }, { event: 'approval_needed', run, approval: approval('a1') });
    expect(get().bar.answering).toBe(false);
    get().press(1000);
    get().release(2000);
    expect(sent).toEqual([]);
    expect(get().bar.answering).toBe(true);
    say({ event: 'approval_settled', run, approval: 'a1', settlement: 'denied' });
    expect(get().bar.answering).toBe(false);
  });

  test('answering one card gives the keyboard back; the card behind it waits for its own press', () => {
    const { get, sent, say } = island();
    say(
      { event: 'started', run },
      { event: 'approval_needed', run, approval: approval('a1') },
      { event: 'approval_needed', run, approval: approval('a2') },
    );
    get().press(1000);
    get().answer('a1', { kind: 'no' });
    expect(sent).toEqual([{ command: 'deny', approval: 'a1' }]);
    expect(get().bar.answering).toBe(false);
    get().press(2000);
    expect(get().bar.answering).toBe(true);
  });

  test('the shortcut on a waiting card closes an open field, so the card shows', () => {
    const { get, say } = island();
    get().words('new note');
    say({ event: 'started', run }, { event: 'approval_needed', run, approval: approval('a1') });
    get().press(1000);
    expect(get().bar.typing).toBeNull();
  });

  test('a card answered from the keyboard gives the keyboard back, so a later card never takes it', () => {
    const { get, say } = island();
    const action: Action = { kind: 'click', target: place.target };
    say(
      { event: 'started', run },
      { event: 'step_started', run, step: 4, action, around: [] },
      { event: 'result_unknown', run, step: 4, action },
    );
    get().press(1000);
    expect(get().bar.answering).toBe(true);
    get().answer('step-4', { kind: 'pick', index: 0 });
    expect(get().bar.answering).toBe(false);
  });

  test('Escape closes typing, then ends a run', () => {
    const { get, sent, say } = island();
    get().words('new note');
    get().escape();
    expect(get().bar.typing).toBe(null);
    say({ event: 'started', run });
    get().escape();
    expect(sent).toEqual([{ command: 'stop', run }]);
  });

  test('typed words start a run', () => {
    const { get, sent } = island();
    get().words(' open Jotter ');
    get().start();
    expect(sent).toEqual([{ command: 'start', instruction: 'open Jotter' }]);
  });
});

describe('a card under the pointer', () => {
  test('an approval holds its time while the pointer is on it, and lets it run when it leaves', () => {
    const { get, sent, say } = island();
    say({ event: 'started', run }, { event: 'approval_needed', run, approval: approval('a1') });
    get().point(true);
    get().point(false);
    expect(sent).toEqual([
      { command: 'hold', approval: 'a1', held: true },
      { command: 'hold', approval: 'a1', held: false },
    ]);
  });

  test('a card behind the typing field is not held', () => {
    const { get, sent, say } = island();
    say({ event: 'started', run }, { event: 'approval_needed', run, approval: approval('a1') });
    get().words('note');
    get().point(true);
    say({ event: 'approval_needed', run, approval: approval('a2') });
    expect(sent).toEqual([]);
  });

  test('an approval that comes under a resting pointer is held; with none asked, nothing is', () => {
    const { get, sent, say } = island();
    say({ event: 'started', run });
    get().point(true);
    expect(sent).toEqual([]);
    say({ event: 'approval_needed', run, approval: approval('a1') });
    say({ event: 'approval_needed', run, approval: approval('a2') });
    expect(sent).toEqual([{ command: 'hold', approval: 'a1', held: true }]);
  });
});

describe('answers', () => {
  test('an answer reaches only the approval it was given for', () => {
    const { get, sent, say } = island();
    say(
      { event: 'started', run },
      { event: 'approval_needed', run, approval: approval('a1') },
      { event: 'approval_needed', run, approval: approval('a2') },
    );
    get().answer('a2', { kind: 'yes' });
    get().answer('a1', { kind: 'no' });
    expect(sent).toEqual([{ command: 'deny', approval: 'a1' }]);
  });

  test('a settled card sends nothing', () => {
    const { get, sent, say } = island();
    say(
      { event: 'started', run },
      { event: 'approval_needed', run, approval: approval('a1') },
      { event: 'approval_settled', run, approval: 'a1', settlement: 'expired' },
    );
    get().answer('a1', { kind: 'yes' });
    expect(sent).toEqual([]);
  });

  test('a replaced question sends nothing, and the new one gets its choice', () => {
    const { get, sent, say } = island();
    say(
      { event: 'started', run },
      { event: 'question_asked', run, question: { id: 'q1', text: 'Which?', choices: ['A', 'B'] } },
      {
        event: 'question_asked',
        run,
        question: { id: 'q2', text: 'Which one?', choices: ['C', 'D'] },
      },
    );
    get().answer('q1', { kind: 'pick', index: 0 });
    get().answer('q2', { kind: 'pick', index: 1 });
    expect(sent).toEqual([
      { command: 'answer_question', run, question: 'q2', answer: { kind: 'choice', index: 1 } },
    ]);
  });

  test('an unknown result is settled by what the person saw, never replayed', () => {
    const { get, sent, say } = island();
    const action: Action = { kind: 'click', target: place.target };
    say(
      { event: 'started', run },
      { event: 'step_started', run, step: 4, action, around: [] },
      { event: 'result_unknown', run, step: 4, action },
    );
    get().answer('step-4', { kind: 'pick', index: 1 });
    expect(sent).toEqual([{ command: 'answer_unknown', run, step: 4, answer: 'did_not_happen' }]);
  });

  test('the did-this-happen card closes once answered, so it takes one answer', () => {
    const { get, sent, say } = island();
    const action: Action = { kind: 'click', target: place.target };
    say(
      { event: 'started', run },
      { event: 'step_started', run, step: 4, action, around: [] },
      { event: 'result_unknown', run, step: 4, action },
    );
    get().answer('step-4', { kind: 'pick', index: 0 });
    expect(asking(get().run)).toBeNull();
    get().answer('step-4', { kind: 'pick', index: 1 });
    expect(sent).toEqual([{ command: 'answer_unknown', run, step: 4, answer: 'happened' }]);
  });

  test('a later step clears the did-this-happen card', () => {
    const { get, sent, say } = island();
    const action: Action = { kind: 'click', target: place.target };
    say(
      { event: 'started', run },
      { event: 'step_started', run, step: 4, action, around: [] },
      { event: 'result_unknown', run, step: 4, action },
      { event: 'step_started', run, step: 5, action, around: [] },
    );
    expect(asking(get().run)).toBeNull();
    get().answer('step-4', { kind: 'pick', index: 0 });
    expect(sent).toEqual([]);
  });

  test('a run that ended takes no answer', () => {
    const { get, sent, say } = island();
    say(
      { event: 'started', run },
      { event: 'approval_needed', run, approval: approval('a1') },
      { event: 'stopped', run },
    );
    get().answer('a1', { kind: 'yes' });
    expect(sent).toEqual([]);
  });
});

describe('acts', () => {
  test('Stop stops the run that is going', () => {
    const { get, sent, say } = island();
    say({ event: 'started', run });
    get().act('stop');
    expect(sent).toEqual([{ command: 'stop', run }]);
  });

  test('turning on asks for the permission the run is missing', () => {
    const { get, sent, say } = island();
    say(
      { event: 'started', run },
      { event: 'failed', run, failure: { kind: 'nothing_heard', heard_words_before: false } },
    );
    get().act('turn_on');
    expect(sent).toEqual([{ command: 'request_permission', permission: 'microphone' }]);
  });

  test('turning on speech opens its settings page', () => {
    const { get, sent, say } = island();
    say(
      { event: 'started', run },
      { event: 'failed', run, failure: { kind: 'speech_turned_off' } },
    );
    get().act('turn_on');
    expect(sent).toEqual([{ command: 'open_speech_settings' }]);
  });

  test('a refused command is shown, not dropped', async () => {
    const { store } = island();
    const refusing = createStore(
      {
        run: () => Promise.reject(new Error('this build has no engine')),
        app: () => Promise.reject(new Error('no')),
        listen: () => () => undefined,
      },
      () => 0,
    );
    refusing.getState().press(0);
    await Promise.resolve();
    await Promise.resolve();
    expect(refusing.getState().bar.refused).toBe(true);
    expect(store.getState().bar.refused).toBe(false);
  });
});

describe('the typing field', () => {
  test('a tap is anything shorter than 300 ms', () => {
    const { get } = island();
    get().press(1000);
    get().release(1299);
    expect(get().bar.typing).toBe('');
    get().escape();
    get().press(2000);
    get().release(2300);
    expect(get().bar.typing).toBe(null);
  });

  test('the shortcut tapped while the field is open closes it, and does not open it again', () => {
    const { get } = island();
    get().words('open No');
    get().press(1000);
    get().release(1010);
    expect(get().bar.typing).toBe(null);
  });

  test('the shortcut held while the field is open speaks instead', () => {
    const { get, sent } = island();
    get().words('open No');
    get().press(1000);
    get().release(1000 + TAP_MS);
    expect(get().bar.typing).toBe(null);
    expect(sent).toEqual([{ command: 'speak' }, { command: 'end_speech', keep: true }]);
  });
});

describe('the resting island', () => {
  test('it opens when the page starts', () => {
    const { get } = island();
    expect(get().bar.opened_ms).toBe(0);
  });

  test('pointing at it and leaving it is kept', () => {
    const { get } = island();
    get().point(true);
    expect(get().bar.pointing).toBe(true);
    get().point(false);
    expect(get().bar.pointing).toBe(false);
  });

  test('only the shell says where the pointer is: a press or a run never changes it', () => {
    const { get, say } = island();
    get().point(true);
    get().press(1000);
    say({ event: 'started', run });
    expect(get().bar.pointing).toBe(true);
  });
});
