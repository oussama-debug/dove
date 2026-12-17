import { z } from 'zod';
import {
  app,
  approvalId,
  byte,
  namedKey,
  questionId,
  shortText,
  consentText,
  keyChord,
  permission,
  point,
  providerId,
  rect,
  runId,
  stepId,
  text,
  trimmedText,
  windowId,
} from './value.js';

export const instruction = trimmedText(2000).brand<'Instruction'>();

const target = z.strictObject({
  role: z.enum(['button', 'link', 'menu_item', 'tab', 'text_field', 'checkbox', 'row', 'other']),
  label: text.nullable().exactOptional(),
  bounds: rect,
});
const around = z.array(shortText).max(4);
const place = z.strictObject({ app, window: windowId, target, around });

const act = z.discriminatedUnion('kind', [
  z.strictObject({
    kind: z.literal('send'),
    place,
    to: shortText.nullable().exactOptional(),
    words: consentText.nullable().exactOptional(),
  }),
  z.strictObject({ kind: z.literal('delete'), place, what: shortText.nullable().exactOptional() }),
  z.strictObject({
    kind: z.literal('pay'),
    place,
    amount: shortText.nullable().exactOptional(),
    to: shortText.nullable().exactOptional(),
  }),
  z.strictObject({ kind: z.literal('install'), place, command: consentText }),
  z.strictObject({ kind: z.literal('open_address'), place, address: consentText }),
  z.strictObject({ kind: z.literal('shortcut'), place, keys: keyChord }),
  z.strictObject({ kind: z.literal('provider_safety_check'), code: text, message: text }),
  z.strictObject({ kind: z.literal('unknown'), place }),
]);

const approval = z.strictObject({
  id: approvalId,
  asked_at_unix_s: z.uint32(),
  expires_at_unix_s: z.uint32().nullable().exactOptional(),
  act,
  people: z.uint32().nullable().exactOptional(),
  can_undo: z.boolean().nullable().exactOptional(),
  warning: z
    .enum(['address_not_named', 'carries_file_text', 'runs_downloaded_code'])
    .nullable()
    .exactOptional(),
});

export const settlement = z.enum(['allowed', 'denied', 'expired', 'changed']);
export const consequence = z.enum(['send', 'pay', 'delete', 'install', 'leave']);

export const action = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('move'), to: point }),
  z.strictObject({ kind: z.literal('click'), target }),
  z.strictObject({ kind: z.literal('type'), target, characters: z.uint32() }),
  z.strictObject({ kind: z.literal('key_press'), target, key: namedKey }),
  z.strictObject({ kind: z.literal('shortcut'), keys: keyChord }),
  z.strictObject({ kind: z.literal('drag'), from: point, to: point }),
  z.strictObject({ kind: z.literal('scroll'), target }),
  z.strictObject({ kind: z.literal('open_address'), target, characters: z.uint32() }),
  z.strictObject({ kind: z.literal('open_app'), app }),
]);

const mark = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('point'), at: point }),
  z.strictObject({ kind: z.literal('highlight'), bounds: rect }),
  z.strictObject({ kind: z.literal('teach'), bounds: rect, note: text }),
]);

export const failure = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('permission_missing'), permission }),
  z.strictObject({ kind: z.literal('key_needed'), provider: providerId }),
  z.strictObject({ kind: z.literal('provider_unreachable'), provider: providerId }),
  z.strictObject({ kind: z.literal('offline') }),
  z.strictObject({
    kind: z.literal('speech_not_understood'),
    heard: shortText.nullable().exactOptional(),
  }),
  z.strictObject({ kind: z.literal('nothing_heard'), heard_words_before: z.boolean() }),
  z.strictObject({ kind: z.literal('speech_model_missing') }),
  z.strictObject({ kind: z.literal('speech_unavailable') }),
  z.strictObject({ kind: z.literal('speech_turned_off') }),
  z.strictObject({ kind: z.literal('app_closed'), app }),
  z.strictObject({ kind: z.literal('display_gone') }),
  z.strictObject({ kind: z.literal('history_unreadable') }),
  z.strictObject({ kind: z.literal('unexpected') }),
]);

export const runCommand = z.discriminatedUnion('command', [
  z.strictObject({ command: z.literal('start'), instruction }),
  z.strictObject({ command: z.literal('speak') }),
  z.strictObject({ command: z.literal('end_speech'), keep: z.boolean() }),
  z.strictObject({ command: z.literal('approve'), approval: approvalId }),
  z.strictObject({ command: z.literal('deny'), approval: approvalId }),
  z.strictObject({ command: z.literal('hold'), approval: approvalId, held: z.boolean() }),
  z.strictObject({ command: z.literal('pause'), run: runId }),
  z.strictObject({ command: z.literal('resume'), run: runId }),
  z.strictObject({ command: z.literal('stop'), run: runId }),
  z.strictObject({
    command: z.literal('answer_unknown'),
    run: runId,
    step: stepId,
    answer: z.enum(['happened', 'did_not_happen', 'stop_run']),
  }),
  z.strictObject({
    command: z.literal('answer_question'),
    run: runId,
    question: questionId,
    answer: z.discriminatedUnion('kind', [
      z.strictObject({ kind: z.literal('choice'), index: byte }),
      z.strictObject({ kind: z.literal('words'), words: instruction }),
    ]),
  }),
  z.strictObject({ command: z.literal('add_words'), run: runId, words: instruction }),
]);

export const runEvent = z.discriminatedUnion('event', [
  z.strictObject({ event: z.literal('started'), run: runId }),
  z.strictObject({ event: z.literal('listening'), run: runId }),
  z.strictObject({ event: z.literal('getting_ready'), run: runId, window: rect }),
  z.strictObject({
    event: z.literal('transcript'),
    run: runId,
    text,
    stage: z.enum(['partial', 'final']),
  }),
  z.strictObject({ event: z.literal('step_started'), run: runId, step: stepId, action, around }),
  z.strictObject({ event: z.literal('step_finished'), run: runId, step: stepId }),
  z.strictObject({
    event: z.literal('step_retried'),
    run: runId,
    step: stepId,
    reason: z.enum(['moved', 'gone', 'several_matches', 'no_effect']),
  }),
  z.strictObject({ event: z.literal('result_unknown'), run: runId, step: stepId, action }),
  z.strictObject({ event: z.literal('approval_needed'), run: runId, approval }),
  z.strictObject({
    event: z.literal('approval_settled'),
    run: runId,
    approval: approvalId,
    settlement,
  }),
  z.strictObject({
    event: z.literal('approval_timed'),
    run: runId,
    approval: approvalId,
    expires_at_unix_s: z.uint32(),
    held_s: z.uint32().nullable().exactOptional(),
  }),
  z.strictObject({
    event: z.literal('course_changed'),
    run: runId,
    replaced: shortText.nullable().exactOptional(),
    now: shortText,
  }),
  z.strictObject({
    event: z.literal('waiting_for_model'),
    run: runId,
    usual_s: z.uint32().nullable().exactOptional(),
  }),
  z.strictObject({
    event: z.literal('question_asked'),
    run: runId,
    question: z.strictObject({
      id: questionId,
      text: shortText,
      choices: z
        .array(shortText)
        .refine((choices) => choices.length !== 1 && choices.length <= 4, 'no choices or 2 to 4'),
    }),
  }),
  z.strictObject({ event: z.literal('annotation'), run: runId, mark }),
  z.strictObject({
    event: z.literal('paused'),
    run: runId,
    reason: z.discriminatedUnion('kind', [
      z.strictObject({ kind: z.literal('person_paused') }),
      z.strictObject({ kind: z.literal('person_took_over') }),
      z.strictObject({ kind: z.literal('own_window_has_keyboard') }),
      z.strictObject({ kind: z.literal('secure_typing') }),
      z.strictObject({ kind: z.literal('listener_off') }),
      z.strictObject({ kind: z.literal('one_time_code') }),
      z.strictObject({ kind: z.literal('offline') }),
      z.strictObject({ kind: z.literal('approval_expired') }),
      z.strictObject({ kind: z.literal('permission_off'), permission }),
    ]),
  }),
  z.strictObject({ event: z.literal('resumed'), run: runId }),
  z.strictObject({
    event: z.literal('finished'),
    run: runId,
    summary: text,
    check: z.discriminatedUnion('kind', [
      z.strictObject({ kind: z.literal('seen'), what: shortText }),
      z.strictObject({ kind: z.literal('not_seen'), why: shortText }),
      z.strictObject({
        kind: z.literal('not_done'),
        why: shortText,
        reason: z.enum([
          'person',
          'refused',
          'missed',
          'partly_typed',
          'model_failed',
          'model_said',
          'microphone',
        ]),
      }),
    ]),
  }),
  z.strictObject({
    event: z.literal('stopped'),
    run: runId,
    not_done: shortText.nullable().exactOptional(),
  }),
  z.strictObject({ event: z.literal('failed'), run: runId, failure }),
]);
