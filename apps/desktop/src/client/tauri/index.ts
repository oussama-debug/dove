import { appEvent, runEvent } from '@dove/contract';
import { Channel, invoke } from '@tauri-apps/api/core';
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { z } from 'zod';
import type { Client, Message } from '#desktop/client/client.js';

const message = z.discriminatedUnion('from', [
  z.strictObject({ from: z.literal('run'), event: runEvent }),
  z.strictObject({ from: z.literal('app'), event: appEvent }),
]);

/**
 * The one judge of what our own shell sends. A payload off its schema breaks the contract between the two
 * halves of the app: its name goes to the shell's log, and a page that shows a refusal is refused.
 */
function understood<T>(
  schema: z.ZodType<T>,
  what: string,
  hear: (value: T) => void,
  refuse?: () => void,
): (raw: unknown) => void {
  return (raw) => {
    const heard = schema.safeParse(raw);
    if (heard.success) {
      hear(heard.data);
      return;
    }
    reportBroken(what);
    refuse?.();
  };
}

type Ear = { readonly hear: (message: Message) => void; readonly refuse: () => void };

/** The real client: commands go to the shell, and every message comes back in order on one channel. */
export function createClient(): Client {
  const ears = new Set<Ear>();
  const channel = new Channel<unknown>(
    understood(
      message,
      'message_not_understood',
      (heard) => {
        for (const { hear } of ears) hear(heard);
      },
      () => {
        for (const { refuse } of ears) refuse();
      },
    ),
  );
  const ready = invoke('messages', { channel });
  return {
    run: async (command) => {
      await ready;
      await invoke('run', { command });
    },
    app: async (command) => {
      await ready;
      await invoke('app', { command });
    },
    listen: (hear, refuse) => {
      const ear = { hear, refuse };
      ears.add(ear);
      return () => {
        ears.delete(ear);
      };
    },
  };
}

const shortcut = z.strictObject({
  state: z.enum(['pressed', 'released', 'taken']),
  at_ms: z.number(),
});
export type Shortcut = z.infer<typeof shortcut>;

const key = z.strictObject({ state: z.enum(['pressed', 'released']), here: z.boolean() });
export type Key = z.infer<typeof key>;

/** An overlay only: Option+Space went down or up, and whether the island is on this overlay's display. */
export function onKey(hear: (key: Key) => void): Promise<UnlistenFn> {
  const heard = understood(key, 'key_not_understood', hear);
  return listen('key', (event) => heard(event.payload));
}

const placed = z.discriminatedUnion('shape', [
  z.strictObject({ shape: z.literal('notch'), width: z.number(), gone: z.boolean() }),
  z.strictObject({ shape: z.literal('menu_bar'), gone: z.boolean() }),
  z.strictObject({ shape: z.literal('full_screen'), gone: z.boolean() }),
]);
export type Placed = z.infer<typeof placed>;

/** The bar only: Option+Space went down or up, or another app holds it. */
export function onShortcut(
  hear: (shortcut: Shortcut) => void,
  refuse: () => void,
): Promise<UnlistenFn> {
  const heard = understood(shortcut, 'shortcut_not_understood', hear, refuse);
  return listen('shortcut', (event) => heard(event.payload));
}

/** The bar only: the shape of the top of the display the island is on, and whether the run's display went away. */
export function onPlaced(hear: (placed: Placed) => void, refuse: () => void): Promise<UnlistenFn> {
  const heard = understood(placed, 'placed_not_understood', hear, refuse);
  return listen('placed', (event) => heard(event.payload));
}

const pointer = z.strictObject({ over: z.boolean() });
export type Pointer = z.infer<typeof pointer>;

/** The bar only: the pointer came onto the island's rectangle or left it, as the shell sees it. */
export function onPointer(
  hear: (pointer: Pointer) => void,
  refuse: () => void,
): Promise<UnlistenFn> {
  const heard = understood(pointer, 'pointer_not_understood', hear, refuse);
  return listen('pointer', (event) => heard(event.payload));
}

export type Island = {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
};

/**
 * The bar only: call after each draw. Only this rectangle takes the mouse; `run` keeps the bar on its display;
 * `press_ms` is the `at_ms` of the press this draw answers, so the shell times that draw alone; `typing`
 * says the field is open, so the shell gives the bar the keyboard, and takes it back when it closes.
 */
export function drawn(
  island: Island,
  run: boolean,
  press_ms: number | null,
  typing: boolean,
): Promise<void> {
  return emit('island', { island, run, press_ms, typing });
}

const display = z.strictObject({
  x_pt: z.number(),
  y_pt: z.number(),
  width_pt: z.number(),
  height_pt: z.number(),
});
export type Display = z.infer<typeof display>;

/** An overlay only: the display it covers, in points, in the same space as the elements' bounds. */
export function onDisplay(hear: (given: Display) => void): Promise<UnlistenFn> {
  const heard = understood(display, 'display_not_understood', hear);
  return listen('display', (event) => heard(event.payload));
}

/** A page's own failure, by a fixed name and nothing else, to the shell's log. */
export function reportBroken(what: string): void {
  // Nothing is left to tell when the shell itself cannot be reached.
  emit('broken', { page: getCurrentWindow().label, what }).catch(() => undefined);
}

/**
 * Every page, once loaded: says where macOS put its window, in the page's own units, and each thing the
 * content policy blocks, by directive only. The shell writes both to its log beside the display's frame.
 */
export function reportPage(): void {
  const page = getCurrentWindow().label;
  const said = (event: string, payload: object) => {
    emit(event, { page, ...payload }).catch(() => undefined);
  };
  document.addEventListener('securitypolicyviolation', (event) => {
    said('blocked', { directive: event.effectiveDirective });
  });
  said('page', {
    screen_x: window.screenX,
    screen_y: window.screenY,
    width: window.innerWidth,
    height: window.innerHeight,
    scale: window.devicePixelRatio,
    shown: document.visibilityState === 'visible',
  });
}
