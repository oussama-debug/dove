import type { AppCommand, AppEvent, RunCommand, RunEvent } from '@dove/contract';

export type Message =
  | { readonly from: 'run'; readonly event: RunEvent }
  | { readonly from: 'app'; readonly event: AppEvent };

export type Client = {
  readonly run: (command: RunCommand) => Promise<void>;
  readonly app: (command: AppCommand) => Promise<void>;
  /** `refuse` hears a message our own shell sent off its schema. */
  readonly listen: (hear: (message: Message) => void, refuse: () => void) => () => void;
};
