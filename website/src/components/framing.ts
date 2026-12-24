import type { CSSProperties } from 'react';

export interface Framing {
  /** Width over height, so nothing shifts while the media loads. */
  ratio: string;
  /** A tighter crop for phones, where the whole app window is too small to read. */
  narrow?: { ratio: string; position: string };
}

export function frameStyle({ ratio, narrow }: Framing): CSSProperties {
  return {
    '--ratio': ratio,
    '--narrow-ratio': narrow?.ratio,
    '--narrow-position': narrow?.position,
  } as CSSProperties;
}
