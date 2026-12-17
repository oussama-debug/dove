import { z } from 'zod';
import { action, consequence, failure, instruction, settlement } from './run.js';
import {
  apiKey,
  app,
  byte,
  httpsAddress,
  keyChord,
  keyEnding,
  permission,
  providerId,
  runId,
  shortText,
  stepId,
  trimmedText,
} from './value.js';

const mode = z.enum(['fast', 'balanced', 'careful']);
const settings = z.strictObject({
  provider: providerId,
  mode,
  halo: z.strictObject({ red: byte, green: byte, blue: byte }).nullable().exactOptional(),
  open_at_login: z.boolean(),
  live_voice: z.boolean(),
  press_twice: z.boolean(),
  shortcut: keyChord,
});
const free = z.enum(['allow', 'ask', 'never']);
const rules = z.strictObject({
  excluded_apps: z.array(app),
  newline_apps: z.array(app),
  private_menus: z.array(shortText).exactOptional(),
  ask_before_typing: z.array(app).exactOptional(),
  ask_words: z
    .record(shortText, z.array(z.strictObject({ words: shortText, risk: consequence })).min(1))
    .refine((lists) => Object.keys(lists).length > 0, 'at least one language'),
  acts: z.strictObject({
    read_and_scroll: free,
    links_tabs_menus: free,
    safe_shortcuts: free,
    send: free,
    delete: free,
    pay: free,
    install_or_terminal: free,
    other_shortcuts: free,
    unreadable_button: free,
  }),
});
const pageSize = z.uint32().refine((size) => [10, 20, 50].includes(size), '10, 20 or 50');
export const historyQuery = trimmedText(200).brand<'HistoryQuery'>();

const provider = z.strictObject({
  id: providerId,
  name: shortText,
  key: z.discriminatedUnion('kind', [
    z.strictObject({ kind: z.literal('not_needed') }),
    z.strictObject({ kind: z.literal('missing') }),
    z.strictObject({ kind: z.literal('saved'), ends_in: keyEnding }),
    z.strictObject({ kind: z.literal('works'), ends_in: keyEnding }),
    z.strictObject({ kind: z.literal('not_checked'), ends_in: keyEnding }),
    z.strictObject({ kind: z.literal('refused'), ends_in: keyEnding, at_unix_s: z.uint32() }),
  ]),
  modes: z
    .array(z.strictObject({ mode, model: shortText }))
    .min(1)
    .refine(
      (offers) => new Set(offers.map((offer) => offer.mode)).size === offers.length,
      'each mode once',
    ),
  retention: z.strictObject({ text: shortText, address: httpsAddress }),
  live_voice: z.boolean(),
});

const runSummary = z.strictObject({
  run: runId,
  instruction,
  started_at_unix_s: z.uint32(),
  outcome: z.discriminatedUnion('kind', [
    z.strictObject({ kind: z.literal('completed'), checked: z.boolean() }),
    z.strictObject({ kind: z.literal('stopped') }),
    z.strictObject({ kind: z.literal('failed'), failure }),
    z.strictObject({ kind: z.literal('result_unknown') }),
  ]),
  provider: providerId,
  mode,
  app: app.nullable().exactOptional(),
});

export const appCommand = z.discriminatedUnion('command', [
  z.strictObject({ command: z.literal('permissions') }),
  z.strictObject({ command: z.literal('request_permission'), permission }),
  z.strictObject({ command: z.literal('open_speech_settings') }),
  z.strictObject({ command: z.literal('providers') }),
  z.strictObject({ command: z.literal('settings') }),
  z.strictObject({ command: z.literal('update_settings'), settings }),
  z.strictObject({ command: z.literal('rules') }),
  z.strictObject({ command: z.literal('update_rules'), rules }),
  z.strictObject({ command: z.literal('set_key'), provider: providerId, key: apiKey }),
  z.strictObject({ command: z.literal('check_key'), provider: providerId }),
  z.strictObject({ command: z.literal('remove_key'), provider: providerId }),
  z.strictObject({
    command: z.literal('history'),
    query: historyQuery.nullable().exactOptional(),
    size: pageSize,
    page: z.uint32(),
  }),
  z.strictObject({ command: z.literal('show_run'), run: runId }),
  z.strictObject({ command: z.literal('delete_run'), run: runId }),
  z.strictObject({ command: z.literal('delete_all_runs') }),
]);

export const appEvent = z.discriminatedUnion('event', [
  z.strictObject({
    event: z.literal('permission_changed'),
    permission,
    status: z.enum([
      'not_asked',
      'waiting',
      'granted',
      'denied',
      'restart_needed',
      'on_but_refused',
    ]),
  }),
  z.strictObject({ event: z.literal('providers_listed'), providers: z.array(provider) }),
  z.strictObject({ event: z.literal('settings_changed'), settings }),
  z.strictObject({ event: z.literal('rules_changed'), rules }),
  z.strictObject({
    event: z.literal('history_listed'),
    page: z.strictObject({
      query: historyQuery.nullable().exactOptional(),
      size: pageSize,
      page: z.uint32(),
      total: z.uint32(),
      runs: z.array(runSummary),
      unreadable: z.array(z.strictObject({ run: runId, started_at_unix_s: z.uint32() })),
    }),
  }),
  z.strictObject({
    event: z.literal('run_shown'),
    detail: z.strictObject({
      summary: runSummary,
      steps: z.array(
        z.strictObject({
          step: stepId,
          action,
          outcome: z.enum(['done', 'not_done', 'unknown']),
          worked_s: z.uint32(),
          waited_s: z.uint32(),
          asked: settlement.nullable().exactOptional(),
          added_words: instruction.nullable().exactOptional(),
        }),
      ),
    }),
  }),
  z.strictObject({ event: z.literal('run_deleted'), run: runId }),
  z.strictObject({ event: z.literal('all_runs_deleted') }),
  z.strictObject({
    event: z.literal('command_failed'),
    failure: z.discriminatedUnion('kind', [
      z.strictObject({ kind: z.literal('key_not_saved'), provider: providerId }),
      z.strictObject({ kind: z.literal('unknown_provider'), provider: providerId }),
      z.strictObject({ kind: z.literal('settings_not_saved') }),
      z.strictObject({ kind: z.literal('run_not_deleted'), run: runId }),
      z.strictObject({ kind: z.literal('run_unreadable'), run: runId }),
      z.strictObject({ kind: z.literal('runs_not_deleted') }),
      z.strictObject({ kind: z.literal('history_not_loaded') }),
      z.strictObject({ kind: z.literal('history_unreadable') }),
      z.strictObject({
        kind: z.literal('shortcut_taken'),
        by: shortText.nullable().exactOptional(),
      }),
      z.strictObject({ kind: z.literal('no_live_voice'), provider: providerId }),
    ]),
  }),
]);
