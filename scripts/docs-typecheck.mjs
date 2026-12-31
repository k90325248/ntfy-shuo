// Type-checks the documentation site's own files. The site has no tsconfig.json for
// `nuxt typecheck site` to go by, so vue-tsc is given the ones Nuxt writes for it. They take in
// Docus as well, which has type errors of its own: those are counted, and only the site's fail.
//
//   pnpm docs:typecheck
import { spawnSync } from 'node:child_process';

function run(...args) {
  const { status, stdout, stderr } = spawnSync('pnpm', ['exec', ...args], {
    encoding: 'utf8',
    shell: process.platform === 'win32'
  });
  return { status, output: stdout + stderr };
}

function stop({ status, output }) {
  process.stdout.write(output);
  process.exit(status ?? 1);
}

// Writes site/.nuxt, where those files are.
const prepared = run('nuxt', 'prepare', 'site');
if (prepared.status !== 0) stop(prepared);

const ours = [];
let theirs = 0;
// The pages and components, then nuxt.config.ts and the modules.
for (const part of ['app', 'node']) {
  const checked = run('vue-tsc', '--noEmit', '-p', `site/.nuxt/tsconfig.${part}.json`);
  const errors = checked.output.split('\n').filter((line) => line.includes('error TS'));
  // It failed without naming a single error: it did not get as far as checking.
  if (checked.status !== 0 && !errors.length) stop(checked);
  for (const line of errors) {
    if (/^(\.\.\/)*node_modules\//.test(line)) theirs += 1;
    else ours.push(line);
  }
}

if (theirs) console.log(`Left aside: ${theirs} type error${theirs === 1 ? '' : 's'} inside installed packages`);
if (ours.length) {
  console.error(ours.join('\n'));
  process.exit(1);
}
console.log('The documentation site has no type errors of its own');
