import { readFileSync } from 'node:fs';

export const repository = 'k90325248/ntfy-shuo';
export const targets = ['darwin-aarch64', 'windows-x86_64'];

/** The project's version, which package.json, Tauri and Cargo must agree on; on a tag build the tag too. */
export function projectVersion() {
  const version = JSON.parse(readFileSync('package.json', 'utf8')).version;
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)) throw new Error(`Unsupported version ${version}`);
  const tauri = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).version;
  const cargo = readFileSync('src-tauri/Cargo.toml', 'utf8').match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  const lock = readFileSync('src-tauri/Cargo.lock', 'utf8').match(/name = "ntfy-shuo"\r?\nversion = "([^"]+)"/)?.[1];
  if ([tauri, cargo, lock].some((value) => value !== version))
    throw new Error('package.json, tauri.conf.json, Cargo.toml and Cargo.lock versions must match');
  if (process.env.GITHUB_REF_TYPE === 'tag' && process.env.GITHUB_REF_NAME !== `v${version}`)
    throw new Error(`Tag ${process.env.GITHUB_REF_NAME} does not match version ${version}`);
  return version;
}
