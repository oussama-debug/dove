import { useSettled } from './line';
import type { Answer } from './view';

type Choice = { readonly title: string; readonly detail?: string };
type Props = { readonly choices: readonly Choice[]; readonly answer: (answer: Answer) => void };

/** One button for each answer. With a second line they stand tall, numbered for the keys; without, they share a row. */
export function Choices({ choices, answer }: Props) {
  const settled = useSettled();
  const pick = (index: number) => {
    if (settled()) answer({ kind: 'pick', index });
  };
  const tall = choices.some((c) => c.detail !== undefined);
  return (
    <div className={tall ? 'chs' : 'bts two'}>
      {choices.map((c, i) => (
        <button key={i} type="button" className={tall ? 'ch' : 'b'} onClick={() => pick(i)}>
          {tall ? (
            <>
              <span>
                <b>{c.title}</b>
                <span>{c.detail}</span>
              </span>
              <span className="k on1" aria-hidden="true">
                {i + 1}
              </span>
            </>
          ) : (
            c.title
          )}
        </button>
      ))}
    </div>
  );
}

/** The number keys pick, while the card has your keys. */
export const pickKey = (key: string, count: number) => {
  const n = Number(key);
  return Number.isInteger(n) && n >= 1 && n <= count ? n - 1 : undefined;
};
