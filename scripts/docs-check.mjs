// Checks the built documentation site for what rendering it lets through:
//
// - a link inside the site that names a heading the page does not have (a link to a missing page
//   already stops the rendering);
// - two addresses of one language that show the same page, which is what happens to a page put
//   at the top of a language's folder (site/modules/release-notes.ts).
//
//   pnpm docs:generate && pnpm docs:check
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';

const root = resolve(import.meta.dirname, '../site/.output/public');

/** `&amp;` and the like, as they stand in an attribute. */
const plain = (text) =>
  text
    .replaceAll('&quot;', '"')
    .replaceAll('&#39;', "'")
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('&amp;', '&');

/** Every rendered page: its address inside the site, without slashes around it, and its HTML. */
function pages(dir = root, found = new Map()) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) pages(path, found);
    else if (entry.name === 'index.html')
      found.set(relative(root, dir).split(sep).join('/'), readFileSync(path, 'utf8'));
  }
  return found;
}

/**
 * The links that lead nowhere. `base` is what the site's own addresses start with, which the
 * pages say themselves.
 */
export function brokenLinks(rendered, base, exists = (path) => existsSync(join(root, path))) {
  const headings = new Map(
    [...rendered].map(([page, html]) => [
      page,
      new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((id) => plain(id[1])))
    ])
  );
  const broken = [];
  let checked = 0;
  for (const [page, html] of rendered) {
    for (const [, written] of html.matchAll(/<a\b[^>]*\shref="([^"]+)"/g)) {
      const href = plain(written);
      if (!href.startsWith(base)) continue;
      checked += 1;
      const [path, heading] = href.slice(base.length).split('#');
      const target = path.replace(/^\/+|\/+$/g, '');
      if (!rendered.has(target)) {
        // A file that is not a page: an image, the sitemap.
        if (!exists(target)) broken.push(`${page || '/'}: ${href} (no such page)`);
      } else if (heading && !headings.get(target).has(decodeURIComponent(heading))) {
        broken.push(`${page || '/'}: ${href} (no such heading)`);
      }
    }
  }
  return { broken, checked };
}

/** The addresses of one language that show a page with the same title and description. */
export function samePages(rendered) {
  const shown = new Map();
  for (const [page, html] of rendered) {
    const title = html.match(/<title>([^<]*)<\/title>/)?.[1] ?? '';
    const description = html.match(/<meta name="description" content="([^"]*)"/)?.[1] ?? '';
    const key = `${page.split('/')[0]}\n${title}\n${description}`;
    shown.set(key, [...(shown.get(key) ?? []), page || '/']);
  }
  return [...shown.values()].filter((pages) => pages.length > 1).map((pages) => pages.sort().join(' = '));
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  if (!existsSync(root)) {
    console.error('Nothing is built yet: run pnpm docs:generate');
    process.exit(1);
  }
  const rendered = pages();
  // Where the pages load their scripts and styles from shows what the site's addresses start with.
  const base = [...rendered.values()].map((html) => html.match(/="([^"]*\/)_nuxt\//)?.[1]).find(Boolean) ?? '/';
  const { broken, checked } = brokenLinks(rendered, base);
  const same = samePages(rendered);
  if (broken.length)
    console.error(`${broken.length} of ${checked} links inside the site lead nowhere:\n${broken.join('\n')}`);
  if (same.length) console.error(`These addresses show the same page:\n${same.join('\n')}`);
  if (broken.length || same.length) process.exit(1);
  console.log(`${rendered.size} pages, each its own; ${checked} links inside the site, all lead somewhere`);
}
