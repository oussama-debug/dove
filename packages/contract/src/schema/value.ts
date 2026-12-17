import { z } from 'zod';

const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const edge = /[\s\u0085]/u;
const codePoints = (value: string) => Array.from(value).length;

const trimEdges = (value: string) => {
  let start = 0;
  let end = value.length;
  while (start < end && edge.test(value.charAt(start))) start += 1;
  while (end > start && edge.test(value.charAt(end - 1))) end -= 1;
  return value.slice(start, end);
};

export const text = z.string().refine((value) => value.isWellFormed(), 'lone surrogate');

export const trimmedText = (most: number) =>
  text
    .overwrite(trimEdges)
    .refine(
      (value) => value !== '' && codePoints(value) <= most,
      `1 to ${most} characters after trimming`,
    );

export const runId = z.string().regex(uuid).brand<'RunId'>();
export const approvalId = z.string().regex(uuid).brand<'ApprovalId'>();
export const questionId = z.string().regex(uuid).brand<'QuestionId'>();
export const byte = z.int().min(0).max(255);
export const shortText = trimmedText(200).brand<'ShortText'>();
export const httpsAddress = z
  .string()
  .max(2048)
  .regex(/^https:\/\/[\x21-\x7e]+$/)
  .refine((value) => !'/?#'.includes(value.charAt(8)), 'an address needs a host')
  .brand<'HttpsAddress'>();
export const stepId = z.uint32().brand<'StepId'>();
export const windowId = z.uint32().brand<'WindowId'>();
export const providerId = z
  .string()
  .max(32)
  .regex(/^[a-z0-9]+(?:-[a-z0-9]+)*$/)
  .brand<'ProviderId'>();
export const appId = z
  .string()
  .regex(/^[A-Za-z0-9.-]{1,255}$/)
  .brand<'AppId'>();
export const app = z.strictObject({ id: appId, name: shortText });
export const apiKey = z
  .string()
  .regex(/^[\x21-\x7e]{16,512}$/)
  .brand<'ApiKey'>();
export const keyEnding = z
  .string()
  .regex(/^[\x21-\x7e]{4}$/)
  .brand<'KeyEnding'>();
export const consentText = text
  .refine(
    (value) => trimEdges(value) !== '' && codePoints(value) <= 4000,
    '1 to 4000 characters, not blank',
  )
  .brand<'ConsentText'>();

export const point = z.strictObject({ x_pt: z.int32(), y_pt: z.int32() });
export const rect = z.strictObject({
  x_pt: z.int32(),
  y_pt: z.int32(),
  width_pt: z.uint32(),
  height_pt: z.uint32(),
});
export const namedKey = z.enum([
  'return',
  'tab',
  'escape',
  'space',
  'delete',
  'forward_delete',
  'arrow_up',
  'arrow_down',
  'arrow_left',
  'arrow_right',
  'home',
  'end',
  'page_up',
  'page_down',
]);

const spaceOrControl = /^[\p{White_Space}\p{Cc}]$/u;

// A letter means the key without Shift, so one character is folded to lower case when that stays one character.
const foldLetter = (value: string) => {
  const lower = value.toLowerCase();
  return codePoints(value) === 1 && codePoints(lower) === 1 ? lower : value;
};

const key = text
  .overwrite(foldLetter)
  .refine(
    (value) =>
      namedKey.safeParse(value).success || (codePoints(value) === 1 && !spaceOrControl.test(value)),
    'one character, or a key name such as space or arrow_left',
  )
  .brand<'Key'>();

export const keyChord = z.strictObject({
  modifiers: z
    .strictObject({
      command: z.boolean(),
      option: z.boolean(),
      control: z.boolean(),
      shift: z.boolean(),
    })
    .refine(
      (held) => held.command || held.option || held.control,
      'hold command, option or control',
    ),
  key,
});

export const permission = z.enum([
  'screen_recording',
  'accessibility',
  'input_monitoring',
  'microphone',
  'speech_recognition',
]);
