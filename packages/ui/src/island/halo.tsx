import type { Light, Tone } from './view';

/** The light round the island. Off draws nothing; the system's own settings turn it into a solid line. */
export function Halo({ tone, light }: { readonly tone: Tone; readonly light: Light }) {
  if (light === 'off') return null;
  return (
    <div className={`hal ${tone} ${light}`} aria-hidden="true">
      <i className="far" />
      <i className="near" />
      <i className="hot" />
      <i className="rim" />
    </div>
  );
}
