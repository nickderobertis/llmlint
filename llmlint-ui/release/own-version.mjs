// llmlint-ui/Cargo.lock names llmlint's own version: the root crate's, which its release PR
// moves with no edit here, and which any cargo command of this workspace then writes into the
// lockfile. So what holds that file reads it without that version.
const OWN = /(name = "llmlint"\r?\nversion = )"[^"]*"/;

/** The lockfile `text`, the same whatever llmlint's own version is. */
export const withoutOwnVersion = (text) => text.replace(OWN, '$1"any"');
