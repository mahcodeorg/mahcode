// URL policy for links and images in rendered (untrusted) markdown: only
// http, https and mailto schemes, plus scheme-less relative references.
// Image sources may additionally be local absolute image paths (served via
// the daemon's session image route).

import { defaultUrlTransform } from 'react-markdown';
import { localImagePath } from './imagePaths';

const ALLOWED_SCHEME = /^(https?|mailto)$/i;

type NodeLike = { tagName?: string } | null | undefined;

export function safeUrlTransform(value: string, key?: string, node?: NodeLike): string {
  if (key === 'src' && node?.tagName === 'img' && localImagePath(value)) return value;
  const url = defaultUrlTransform(value);
  if (!url) return '';
  const colon = url.indexOf(':');
  const boundary = url.search(/[/?#]/);
  const hasScheme = colon !== -1 && (boundary === -1 || colon < boundary);
  return !hasScheme || ALLOWED_SCHEME.test(url.slice(0, colon)) ? url : '';
}
