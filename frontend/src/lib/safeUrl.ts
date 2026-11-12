// URL policy for links and images in rendered (untrusted) markdown: only
// http, https and mailto schemes, plus scheme-less relative references.

import { defaultUrlTransform } from 'react-markdown';

const ALLOWED_SCHEME = /^(https?|mailto)$/i;

export function safeUrlTransform(value: string): string {
  const url = defaultUrlTransform(value);
  if (!url) return '';
  const colon = url.indexOf(':');
  const boundary = url.search(/[/?#]/);
  const hasScheme = colon !== -1 && (boundary === -1 || colon < boundary);
  return !hasScheme || ALLOWED_SCHEME.test(url.slice(0, colon)) ? url : '';
}
