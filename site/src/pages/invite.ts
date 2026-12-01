/** An invite code is sixteen Crockford base-32 characters. Links may carry it lower-case, spaced or dashed. */
const CROCKFORD = /^[0-9A-HJKMNP-TV-Z]{16}$/;

/** The code in a /join#CODE link, normalised, or null when the link does not carry one. */
export function inviteCode(hash: string): string | null {
  let raw = '';
  try {
    raw = decodeURIComponent(hash.replace(/^#/, ''));
  } catch {
    return null;
  }
  raw = raw.toUpperCase().replace(/[\s-]+/g, '');
  return CROCKFORD.test(raw) ? raw : null;
}

/** The code in groups of four, the way it is read out and pasted: ABCD-EFGH-JKMN-PQRS. */
export function prettyCode(code: string): string {
  return code.replace(/(.{4})(?=.)/g, '$1-');
}
