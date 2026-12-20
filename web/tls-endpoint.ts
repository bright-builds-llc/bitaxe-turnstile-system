/** Strictly match the firmware's signed TLS lease endpoint on the original wire bytes. */
export function validTlsEndpoint(value: string): boolean {
  const maybeMatch = /^stratum\+ssl:\/\/([a-z0-9.-]{1,253}):([1-9][0-9]{0,4})\/$/u.exec(value);
  if (!maybeMatch || maybeMatch[0] !== value || Number(maybeMatch[2]) > 65535) return false;
  const labels = maybeMatch[1]!.split(".");
  return labels.length >= 2 && /[a-z]/u.test(labels.at(-1)!) &&
    labels.every(label => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/u.test(label));
}
