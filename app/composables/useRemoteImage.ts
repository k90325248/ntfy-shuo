// The pictures that messages point to. The window's content security policy lets it load nothing
// from outside the app, so the app fetches them (the `external_image` command) and the window shows
// the bytes.

/** How many pictures are kept ready to show again. */
const KEPT = 60;

/** Address to object URL, most recently used last. */
const cache = new Map<string, Promise<string>>();

/** The type the window needs to be told: it recognizes every other kind of picture by itself. */
function typeOf(bytes: Uint8Array): string {
  const start = new TextDecoder().decode(bytes.slice(0, 256)).trimStart().toLowerCase();
  return start.startsWith('<svg') || start.startsWith('<?xml') ? 'image/svg+xml' : '';
}

export function objectUrlOf(bytes: ArrayBuffer): string {
  return URL.createObjectURL(new Blob([bytes], { type: typeOf(new Uint8Array(bytes)) }));
}

/** An address the window can show for a picture anywhere on the web. Fails if the picture cannot be had. */
export function remoteImage(url: string): Promise<string> {
  const known = cache.get(url);
  if (known) {
    cache.delete(url);
    cache.set(url, known);
    return known;
  }
  const fetched = backend<ArrayBuffer>('external_image', { url }).then(objectUrlOf);
  cache.set(url, fetched);
  fetched.catch(() => cache.delete(url));
  if (cache.size > KEPT) {
    const [oldest, objectUrl] = cache.entries().next().value!;
    cache.delete(oldest);
    // A picture already on screen stays there; only new uses need the address.
    void objectUrl.then((objectUrl) => URL.revokeObjectURL(objectUrl)).catch(() => {});
  }
  return fetched;
}
