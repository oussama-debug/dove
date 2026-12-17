import {
  CircleHelp,
  Clock,
  Cursor as CursorDuo,
  Keyboard,
  Lock,
  Mic,
  Mouse,
  Pause,
  Pencil,
  Play,
  Presentation,
  Stop,
  TriangleAlert,
  WifiOff,
} from 'kubai-icons-react/duotone';
import {
  ArrowUp,
  Check,
  Cursor,
  HandGrab,
  MoreHorizontal,
  RotateCcw,
  TextCursor,
  X,
  type KubaiIconComponent,
} from 'kubai-icons-react/line';

// The closed set of icons dove draws, named by what they mean. Two-tone where the icon carries a state, line for bare marks.
const icons = {
  failed: TriangleAlert,
  clock: Clock,
  pointer: CursorDuo,
  question: CircleHelp,
  keyboard: Keyboard,
  microphone: Mic,
  mouse: Mouse,
  pause: Pause,
  play: Play,
  stop: Stop,
  edit: Pencil,
  lock: Lock,
  offline: WifiOff,
  showing: Presentation,
  done: Check,
  send: ArrowUp,
  cancel: X,
  again: RotateCcw,
  typing: TextCursor,
  hold: HandGrab,
  more: MoreHorizontal,
} satisfies Record<string, KubaiIconComponent>;

export type IconName = keyof typeof icons;

// No icon moves on hover, and screen readers skip them: the words beside them carry the meaning.
const still = { strokeWidth: 1.6, trigger: 'none', 'aria-hidden': true } as const;

export function Icon({ name, size = 16 }: { name: IconName; size?: 12 | 14 | 16 | 17 | 20 }) {
  const Drawn = icons[name];
  return <Drawn {...still} size={size} className="block flex-none" />;
}

/** The pointer dove draws on the screen, and its glow. */
export function ScreenPointer(props: { size: number; strokeWidth: number; className: string }) {
  return <Cursor {...still} {...props} />;
}
