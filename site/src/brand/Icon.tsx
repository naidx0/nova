import { ICON_PATHS, type IconName } from './icons.gen';

/** One Hugeicons drawing (stroke rounded, 24 grid, stroke 1.5) in the colour of the text beside it. */
export function Icon({ name, size = 18 }: { name: IconName; size?: 14 | 16 | 18 | 20 | 24 }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
      {ICON_PATHS[name].map((d, i) => (
        <path key={i} d={d} />
      ))}
    </svg>
  );
}

export type { IconName };
