// Docus builds a page's own address (og:url) and the addresses of its other languages (hreflang)
// from the site's origin and the route. That leaves out the sub-path the site is published under,
// so those addresses would lead nowhere. The sub-path is put back as the tags are written, on the
// server and in the browser alike.
export default defineNuxtPlugin(() => {
  const base = useRuntimeConfig().app.baseURL;
  const origin = String(useSiteConfig().url ?? '').replace(/\/+$/, '');
  if (base === '/' || !origin) return;

  const withBase = (address: unknown) =>
    typeof address === 'string' && address.startsWith(`${origin}/`) && !address.startsWith(`${origin}${base}`)
      ? `${origin}${base}${address.slice(origin.length + 1)}`
      : address;

  injectHead().hooks?.hook('tags:resolve', ({ tags }) => {
    for (const { tag, props } of tags) {
      if (tag === 'link' && props.rel === 'alternate' && props.hreflang) props.href = withBase(props.href) as string;
      if (tag === 'meta' && props.property === 'og:url') props.content = withBase(props.content) as string;
    }
  });
});
