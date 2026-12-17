import { useId } from 'react';

// Drawn on a 1024 square: six round lobes round the centre, their outline arc by arc.
const CENTRE = 512;
const LOBES = 6;
const PHASE = 0.3;
const OUT = 138;
const LOBE = 168;
const STEP = Math.PI / LOBES;
const NECK = OUT * Math.cos(STEP) + Math.sqrt(LOBE ** 2 - (OUT * Math.sin(STEP)) ** 2);
const REACH = OUT + LOBE;

const at = (angle: number) =>
  `${(CENTRE + NECK * Math.cos(angle)).toFixed(2)} ${(CENTRE + NECK * Math.sin(angle)).toFixed(2)}`;
const CLOUD = `M${at(PHASE - STEP)}${Array.from(
  { length: LOBES },
  (_, j) => ` A${LOBE} ${LOBE} 0 0 1 ${at(PHASE + 2 * STEP * j + STEP)}`,
).join('')}Z`;

const BODY =
  'M17 3C18.6568 3 20 4.34314 20 6V10C20 14.4183 16.4183 18 12 18H3.05869C2.47399 18 2 17.526 2 16.9413C2 16.6589 2.11285 16.3882 2.31345 16.1894L14.4966 4.11494C15.1353 3.40525 16.0452 3 17 3Z';
const BEAK = 'M22 8L20 6V8H22Z';

// Each blur in drawing units, and the least it keeps on screen in points, so a small glass stays as soft as a large one.
const BLURS = {
  halo: [30, 4],
  edge: [5, 1],
  rim: [14, 2],
  deep: [32, 3],
  soft: [3.5, 0.9],
  frost: [2.4, 0.6],
} as const;

// The gradient, the outline to clip by and the blurs, named after this glass so two never share them.
function Defs({ id, size }: { readonly id: string; readonly size: number }) {
  return (
    <defs>
      <radialGradient id={`${id}body`} cx="0.44" cy="0.40" r="0.62">
        <stop offset="0" stopColor="#CBBEFA" />
        <stop offset="0.6" stopColor="#C3B4F8" />
        <stop offset="1" stopColor="#E4DCFE" />
      </radialGradient>
      <clipPath id={`${id}clip`}>
        <path d={CLOUD} />
      </clipPath>
      {Object.entries(BLURS).map(([name, [units, least]]) => (
        <filter
          key={name}
          id={`${id}${name}`}
          filterUnits="userSpaceOnUse"
          x="0"
          y="0"
          width="1024"
          height="1024"
        >
          <feGaussianBlur stdDeviation={Math.max(units, (least * 2 * REACH) / size)} />
        </filter>
      ))}
    </defs>
  );
}

/** The dove inside purple frosted glass, `size` points wide. Its halo spills past the box. */
export function Glass({ size }: { readonly size: number }) {
  const id = useId().replace(/[^\w-]/g, '');
  const url = (name: string) => `url(#${id}${name})`;
  return (
    <svg
      width={size}
      height={size}
      viewBox={`${CENTRE - REACH} ${CENTRE - REACH} ${2 * REACH} ${2 * REACH}`}
      overflow="visible"
      aria-hidden="true"
    >
      <Defs id={id} size={size} />
      <path d={CLOUD} fill="#C9BCFA" opacity="0.6" filter={url('halo')} />
      <g filter={url('soft')}>
        <g filter={url('edge')}>
          <path d={CLOUD} fill={url('body')} />
          <g clipPath={url('clip')}>
            <path
              d={CLOUD}
              fill="none"
              stroke="#9B86EE"
              strokeWidth="150"
              opacity="0.22"
              filter={url('deep')}
            />
          </g>
        </g>
        <g clipPath={url('clip')}>
          <g filter={url('frost')} opacity="0.82">
            <g transform="translate(354.5 372) scale(12.5)" fill="#34286A">
              <path d={BODY} />
              <path d={BEAK} />
            </g>
          </g>
          <path d={CLOUD} fill="#E6DFFE" opacity="0.14" />
          <g filter={url('edge')}>
            <path
              d={CLOUD}
              fill="none"
              stroke="#F7F4FF"
              strokeWidth="56"
              opacity="0.8"
              filter={url('rim')}
            />
          </g>
        </g>
      </g>
    </svg>
  );
}
