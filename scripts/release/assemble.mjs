// With every platform's release-assets/ merged: writes publish-assets/, the files of the GitHub
// release, including the latest.json the app's updater reads.
import { copyFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { projectVersion, repository, targets } from './common.mjs';

const version = projectVersion();
const platforms = {};
for (const target of targets) {
  const record = JSON.parse(readFileSync(`release-assets/${target}.json`, 'utf8'));
  if (record.version !== version || !record.signature || !/^[\w.-]+$/.test(record.file))
    throw new Error(`Invalid record for ${target}`);
  platforms[target] = {
    signature: record.signature,
    url: `https://github.com/${repository}/releases/download/v${version}/${record.file}`
  };
}
mkdirSync('publish-assets', { recursive: true });
for (const name of readdirSync('release-assets').filter((name) => /\.(dmg|exe|tar\.gz)$/.test(name)))
  copyFileSync(`release-assets/${name}`, `publish-assets/${name}`);
const manifest = { version, notes: `Ntfy Shuo ${version}`, pub_date: new Date().toISOString(), platforms };
writeFileSync('publish-assets/latest.json', JSON.stringify(manifest, null, 2) + '\n');
