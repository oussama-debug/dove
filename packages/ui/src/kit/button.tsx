import type { ComponentProps, ReactNode } from 'react';
import { Icon, type IconName } from './icon';

type Tone = 'plain' | 'primary' | 'quiet' | 'danger' | 'destroy';

const tones = {
  plain: 'bg-wash hover:bg-wash2',
  primary: 'bg-pri text-on-pri not-aria-busy:enabled:hover:opacity-88',
  quiet: 'text-muted hover:bg-wash2',
  danger: 'bg-wash text-bad hover:bg-wash2',
  destroy: 'bg-bad text-win not-aria-busy:enabled:hover:opacity-88',
} satisfies Record<Tone, string>;

type Props = Omit<ComponentProps<'button'>, 'children' | 'type' | 'className'> & {
  readonly tone?: Tone;
  readonly size?: 'normal' | 'large';
  readonly busy?: boolean;
  readonly icon?: IconName;
} & (
    | { readonly children: ReactNode }
    | { readonly children?: never; readonly 'aria-label': string }
  );

// Busy keeps the button focusable and its name readable, and drops every press.
export function Button({
  tone = 'plain',
  size = 'normal',
  busy = false,
  icon,
  children,
  onClick,
  ...button
}: Props) {
  const large = size === 'large';
  const width =
    children === undefined
      ? large
        ? 'w-8'
        : 'w-7'
      : large
        ? 'px-3.5'
        : tone === 'quiet'
          ? 'px-2'
          : 'px-3';
  return (
    <button
      type="button"
      {...button}
      aria-busy={busy || undefined}
      aria-disabled={busy || button['aria-disabled']}
      onClick={busy ? undefined : onClick}
      className={`relative inline-flex flex-none items-center justify-center gap-1.5 rounded-[7px] font-medium whitespace-nowrap transition-transform duration-120 ease-out not-aria-busy:active:scale-97 disabled:not-aria-busy:opacity-45 motion-reduce:transition-none motion-reduce:active:scale-100 ${large ? 'h-8' : 'h-7'} ${width} ${tones[tone]}`}
    >
      <span className={`inline-flex items-center gap-1.5 ${busy ? 'opacity-0' : ''}`}>
        {icon && <Icon name={icon} />}
        {children}
      </span>
      {busy && (
        <span
          aria-hidden
          className="absolute top-1/2 left-1/2 -mt-[7px] -ml-[7px] size-3.5 animate-[spin_700ms_linear_infinite] rounded-full border-[1.5px] border-current border-r-transparent motion-reduce:animate-[spin_2.4s_linear_infinite]"
        />
      )}
    </button>
  );
}
