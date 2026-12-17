// @vitest-environment jsdom
import { Channel } from '@tauri-apps/api/core';
import { emit, listen } from '@tauri-apps/api/event';
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import { z } from 'zod';
import { createClient, onPlaced, onPointer, onShortcut } from '#desktop/client/tauri/index.js';

afterEach(clearMocks);

const opened = z.strictObject({ channel: z.instanceof(Channel) });

async function shell() {
  const invoked: unknown[] = [];
  const broken: unknown[] = [];
  mockWindows('bar');
  mockIPC(
    (_command, args) => {
      invoked.push(args);
    },
    { shouldMockEvents: true },
  );
  await listen('broken', (event) => {
    broken.push(event.payload);
  });
  return { invoked, broken };
}

test.each([
  { name: 'shortcut', on: onShortcut, payload: { state: 'held', at_ms: 1 } },
  { name: 'placed', on: onPlaced, payload: { shape: 'round', gone: false } },
  { name: 'pointer', on: onPointer, payload: { over: 'yes' } },
])('a $name off its schema is logged and refused, never heard', async ({ name, on, payload }) => {
  const { broken } = await shell();
  const hear = vi.fn<(value: unknown) => void>();
  const refuse = vi.fn<() => void>();
  await on(hear, refuse);
  await emit(name, payload);
  expect(hear).not.toHaveBeenCalled();
  expect(refuse).toHaveBeenCalledOnce();
  expect(broken).toEqual([{ page: 'bar', what: `${name}_not_understood` }]);
});

test('a pointer on its schema is heard, and nothing is refused', async () => {
  const { broken } = await shell();
  const hear = vi.fn<(value: unknown) => void>();
  const refuse = vi.fn<() => void>();
  await onPointer(hear, refuse);
  await emit('pointer', { over: true });
  expect(hear).toHaveBeenCalledWith({ over: true });
  expect(refuse).not.toHaveBeenCalled();
  expect(broken).toEqual([]);
});

test('a message off its schema is logged and refused, never heard', async () => {
  const { invoked, broken } = await shell();
  const hear = vi.fn<(value: unknown) => void>();
  const refuse = vi.fn<() => void>();
  createClient().listen(hear, refuse);
  const { channel } = opened.parse(invoked[0]);
  channel.onmessage({ from: 'run', event: { event: 'nonsense' } });
  await vi.waitFor(() => expect(broken).toEqual([{ page: 'bar', what: 'message_not_understood' }]));
  expect(hear).not.toHaveBeenCalled();
  expect(refuse).toHaveBeenCalledOnce();
});
