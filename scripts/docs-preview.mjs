// Serves the built documentation site the way GitHub Pages will, to look at it before it is
// published: under the repository's name, a folder answers with its index.html, and an address
// with nothing behind it gets 404.html. Build the site for that address first:
//
//   NUXT_APP_BASE_URL=/ntfy-shuo/ NITRO_PRESET=github_pages pnpm docs:generate
//   pnpm docs:preview
import { readFile, stat } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join, resolve, sep } from 'node:path';

const root = resolve(import.meta.dirname, '../site/.output/public');
const base = '/ntfy-shuo/';
const port = Number(process.env.PORT ?? 3221);

const types = {
  '.css': 'text/css; charset=utf-8',
  '.html': 'text/html; charset=utf-8',
  '.ico': 'image/x-icon',
  '.js': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.md': 'text/markdown; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.txt': 'text/plain; charset=utf-8',
  '.wasm': 'application/wasm',
  '.woff2': 'font/woff2',
  '.xml': 'application/xml; charset=utf-8'
};

/** The file an address stands for, or where the browser is sent instead. */
async function answerTo(pathname) {
  if (pathname === '/') return { redirect: base };
  if (!pathname.startsWith(base)) return {};
  const file = resolve(root, decodeURIComponent(pathname.slice(base.length)));
  if (file !== root && !file.startsWith(root + sep)) return {};
  const found = await stat(file).catch(() => null);
  if (found?.isFile()) return { file };
  if (!found?.isDirectory()) return {};
  // GitHub Pages sends a folder's address without the slash to the one with it.
  if (!pathname.endsWith('/')) return { redirect: `${pathname}/` };
  const index = join(file, 'index.html');
  return (await stat(index).catch(() => null)) ? { file: index } : {};
}

createServer(async (request, response) => {
  const { pathname, search } = new URL(request.url ?? '/', 'http://localhost');
  const { file, redirect } = await answerTo(pathname).catch(() => ({}));
  if (redirect) {
    response.writeHead(301, { location: redirect + search }).end();
    return;
  }
  const sent = file ?? join(root, '404.html');
  const body = await readFile(sent).catch(() => null);
  if (!body) {
    response
      .writeHead(404, { 'content-type': 'text/plain; charset=utf-8' })
      .end('Nothing is built yet: run pnpm docs:generate\n');
    return;
  }
  response
    .writeHead(file ? 200 : 404, { 'content-type': types[extname(sent)] ?? 'application/octet-stream' })
    .end(body);
}).listen(port, '127.0.0.1', () => {
  console.log(`The documentation site is at http://localhost:${port}${base}`);
});
