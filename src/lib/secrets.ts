import { bytesToBase64 } from "./utils";

export const MIN_SECRET_SCRUB_LEN = 4;

function base64Url(value: string): string {
  return bytesToBase64(new TextEncoder().encode(value)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

/** Values that must be erased wherever they appear, in all wire encodings. */
export function secretVariants(secret: string): string[] {
  if (!secret.trim() || Array.from(secret).length < MIN_SECRET_SCRUB_LEN) return [];
  const variants = new Set<string>([secret]);
  variants.add(encodeURIComponent(secret));
  variants.add(bytesToBase64(new TextEncoder().encode(secret)));
  variants.add(base64Url(secret));
  const escaped = JSON.stringify(secret).slice(1, -1);
  variants.add(escaped);
  return [...variants].filter((value) => Array.from(value).length >= MIN_SECRET_SCRUB_LEN).sort((left, right) => right.length - left.length);
}

export function scrubSecrets(value: string | undefined | null, secrets: string[]): string | undefined {
  if (value == null) return value as undefined;
  let next = value;
  for (const secret of secrets) {
    for (const variant of secretVariants(secret)) {
      if (variant) next = next.split(variant).join("[REDACTED]");
    }
  }
  return next;
}
