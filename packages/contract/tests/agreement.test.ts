import { expect, expectTypeOf, test } from 'vitest';
import { z } from 'zod';
import type { AppCommand, AppEvent, RunCommand, RunEvent } from '../src/bindings.js';
import { appCommand, appEvent, historyQuery } from '../src/schema/app.js';
import { instruction, runEvent, runCommand } from '../src/schema/run.js';
import {
  apiKey,
  appId,
  approvalId,
  consentText,
  httpsAddress,
  keyChord,
  keyEnding,
  point,
  providerId,
  rect,
  runId,
  shortText,
  stepId,
} from '../src/schema/value.js';

const RUN = '7f3c2a1e-0b4d-4e8a-9c6f-2d1e5b7a9c30';

const reads = (schema: z.ZodType, json: string) => schema.safeParse(JSON.parse(json)).success;
const written = (schema: z.ZodType, json: string) => {
  const read = schema.safeParse(JSON.parse(json));
  return read.success ? JSON.stringify(read.data) : null;
};
const quoted = (text: string) => JSON.stringify(text);

// Each rule the contract states, with one value it accepts and one it refuses. `agreement.rs` holds the
// same tests in the same order for the Rust types, so a rule read differently shows side by side.

test('an id is a lower-case uuid', () => {
  expect(reads(runId, quoted(RUN))).toBe(true);
  expect(reads(approvalId, quoted(RUN.toUpperCase()))).toBe(false);
});

test('a provider id is lower-case words joined by hyphens, up to 32', () => {
  expect(reads(providerId, '"local-2"')).toBe(true);
  expect(reads(providerId, '"Local"')).toBe(false);
  expect(reads(providerId, quoted('a'.repeat(33)))).toBe(false);
});

test('an app id is letters, digits, dots and hyphens, up to 255', () => {
  expect(reads(appId, '"com.example.Jotter"')).toBe(true);
  expect(reads(appId, '"com example"')).toBe(false);
  expect(reads(appId, quoted('a'.repeat(256)))).toBe(false);
});

test('a key is 16 to 512 printable characters and shows only its last four', () => {
  expect(reads(apiKey, quoted('k'.repeat(16)))).toBe(true);
  expect(reads(apiKey, quoted('k'.repeat(15)))).toBe(false);
  expect(reads(apiKey, '"key with spaces 0123"')).toBe(false);
  expect(reads(keyEnding, '"3f9a"')).toBe(true);
  expect(reads(keyEnding, '"3f9ab"')).toBe(false);
});

test('text is trimmed and holds 1 to 200 characters', () => {
  expect(written(shortText, '"  Jotter  "')).toBe('"Jotter"');
  expect(reads(shortText, '"   "')).toBe(false);
  expect(reads(shortText, quoted('é'.repeat(201)))).toBe(false);
  expect(reads(shortText, '"\\ud800"')).toBe(false);
});

test('a byte order mark is trimmed like a space', () => {
  expect(written(instruction, '"\ufeff Reply to Sam  "')).toBe('"Reply to Sam"');
});

test('an instruction holds up to 2000 characters and a history search 200', () => {
  expect(reads(instruction, quoted('a'.repeat(2000)))).toBe(true);
  expect(reads(instruction, quoted('a'.repeat(2001)))).toBe(false);
  expect(reads(historyQuery, quoted('a'.repeat(200)))).toBe(true);
  expect(reads(historyQuery, quoted('a'.repeat(201)))).toBe(false);
});

test('text to consent to is not blank and up to 4000 characters', () => {
  expect(reads(consentText, '"Kept 30 days"')).toBe(true);
  expect(reads(consentText, '"  "')).toBe(false);
  expect(reads(consentText, quoted('a'.repeat(4001)))).toBe(false);
});

test('an address is https with a host and up to 2048 characters', () => {
  expect(reads(httpsAddress, '"https://example.com/privacy"')).toBe(true);
  expect(reads(httpsAddress, '"http://example.com"')).toBe(false);
  expect(reads(httpsAddress, '"https:///privacy"')).toBe(false);
  expect(reads(httpsAddress, quoted(`https://example.com/${'a'.repeat(2029)}`))).toBe(false);
});

test('numbers stay in their range', () => {
  expect(reads(stepId, '4294967295')).toBe(true);
  expect(reads(stepId, '4294967296')).toBe(false);
  expect(reads(stepId, '-1')).toBe(false);
  expect(reads(point, '{"x_pt":-2147483648,"y_pt":0}')).toBe(true);
  expect(reads(point, '{"x_pt":2147483648,"y_pt":0}')).toBe(false);
  expect(reads(rect, '{"x_pt":0,"y_pt":0,"width_pt":-1,"height_pt":1}')).toBe(false);
});

test('a chord holds command, option or control and one key without shift', () => {
  const chord = (command: boolean, key: string) =>
    `{"modifiers":{"command":${command},"option":false,"control":false,"shift":false},"key":"${key}"}`;
  expect(written(keyChord, chord(true, 'K'))).toBe(chord(true, 'k'));
  expect(reads(keyChord, chord(true, 'arrow_left'))).toBe(true);
  expect(reads(keyChord, chord(false, 'k'))).toBe(false);
  expect(reads(keyChord, chord(true, 'ab'))).toBe(false);
  expect(reads(keyChord, chord(true, ' '))).toBe(false);
});

test('a target has up to 4 labels around it', () => {
  const step = (around: string) =>
    `{"event":"step_started","run":"${RUN}","step":1,"action":{"kind":"move","to":{"x_pt":10,"y_pt":20}},"around":[${around}]}`;
  expect(reads(runEvent, step('"a","b","c","d"'))).toBe(true);
  expect(reads(runEvent, step('"a","b","c","d","e"'))).toBe(false);
});

test('a question has no choices or 2 to 4', () => {
  const question = (choices: string) =>
    `{"event":"question_asked","run":"${RUN}","question":{"id":"${RUN}","text":"Which Sam?","choices":[${choices}]}}`;
  expect(reads(runEvent, question(''))).toBe(true);
  expect(reads(runEvent, question('"Sam Lee","Sam Ito"'))).toBe(true);
  expect(reads(runEvent, question('"Sam Lee"'))).toBe(false);
  expect(reads(runEvent, question('"a","b","c","d","e"'))).toBe(false);
});

test('a provider offers each mode once and at least one', () => {
  const provider = (modes: string) =>
    `{"event":"providers_listed","providers":[{"id":"local","name":"Local","key":{"kind":"not_needed"},"modes":[${modes}],"retention":{"text":"Kept 30 days","address":"https://example.com/privacy"},"live_voice":false}]}`;
  expect(reads(appEvent, provider('{"mode":"fast","model":"m1"}'))).toBe(true);
  expect(reads(appEvent, provider(''))).toBe(false);
  expect(
    reads(appEvent, provider('{"mode":"fast","model":"m1"},{"mode":"fast","model":"m2"}')),
  ).toBe(false);
});

test('a history page holds 10, 20 or 50 runs', () => {
  expect(reads(appCommand, '{"command":"history","size":20,"page":0}')).toBe(true);
  expect(reads(appCommand, '{"command":"history","size":30,"page":0}')).toBe(false);
});

test('a message with a field it does not name is refused', () => {
  const typed = (extra: string) =>
    `{"event":"step_started","run":"${RUN}","step":3,"action":{"kind":"type","target":{"role":"text_field","label":"Message","bounds":{"x_pt":0,"y_pt":0,"width_pt":64,"height_pt":28}},"characters":5${extra}},"around":[]}`;
  expect(reads(runEvent, typed(''))).toBe(true);
  expect(reads(runEvent, typed(',"text":"hello"'))).toBe(false);
});

test('an ask word names one of the risks a word can hold', () => {
  const rules = (risk: string) =>
    `{"command":"update_rules","rules":{"excluded_apps":[],"newline_apps":[],"ask_words":{"fr":[{"words":"supprimer","risk":"${risk}"}]},"acts":{"read_and_scroll":"allow","links_tabs_menus":"allow","safe_shortcuts":"allow","send":"ask","delete":"ask","pay":"ask","install_or_terminal":"ask","other_shortcuts":"ask","unreadable_button":"ask"}}}`;
  expect(reads(appCommand, rules('delete'))).toBe(true);
  expect(reads(appCommand, rules('explode'))).toBe(false);
});

test('ask words hold at least one language and each list at least one word', () => {
  const rules = (words: string) =>
    `{"command":"update_rules","rules":{"excluded_apps":[],"newline_apps":[],"ask_words":${words},"acts":{"read_and_scroll":"allow","links_tabs_menus":"allow","safe_shortcuts":"allow","send":"ask","delete":"ask","pay":"ask","install_or_terminal":"ask","other_shortcuts":"ask","unreadable_button":"ask"}}}`;
  expect(reads(appCommand, rules('{"en":[{"words":"send","risk":"send"}]}'))).toBe(true);
  expect(reads(appCommand, rules('{}'))).toBe(false);
  expect(reads(appCommand, rules('{"en":[{"words":"send","risk":"send"}],"fr":[]}'))).toBe(false);
});

test('the Zod schemas read exactly the generated types', () => {
  expectTypeOf<z.input<typeof runCommand>>().toEqualTypeOf<RunCommand>();
  expectTypeOf<z.input<typeof runEvent>>().toEqualTypeOf<RunEvent>();
  expectTypeOf<z.input<typeof appCommand>>().toEqualTypeOf<AppCommand>();
  expectTypeOf<z.input<typeof appEvent>>().toEqualTypeOf<AppEvent>();
});

type Keys<T> = T extends readonly (infer Item)[]
  ? Keys<Item>
  : T extends object
    ? { [K in keyof T]-?: K | Keys<T[K]> }[keyof T]
    : never;
type Kept = Extract<AppEvent, { event: 'history_listed' | 'run_shown' }>;
type Private = 'around' | 'words' | 'address' | 'place';

test('history holds no typed text and no labels around a target', () => {
  expectTypeOf<Extract<Keys<RunEvent>, Private>>().toEqualTypeOf<Private>();
  expectTypeOf<Extract<Keys<Kept>, Private>>().toEqualTypeOf<never>();
});
