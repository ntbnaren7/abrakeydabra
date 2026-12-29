// Picks the icons the panel uses out of Phosphor and writes ui/icons.js.
//   npm pack @phosphor-icons/core && tar xzf phosphor-icons-core-*.tgz
//   node scripts/icons.mjs package
import { readFileSync, writeFileSync } from 'node:fs'

const from = process.argv[2]
const names = ['laptop', 'desktop', 'keyboard', 'cursor-click', 'gear-six', 'power', 'caret-left', 'warning-circle', 'plus', 'link-break', 'file-text', 'list-magnifying-glass', 'network', 'spinner-gap']
const { version } = JSON.parse(readFileSync(`${from}/package.json`))
const license = readFileSync(`${from}/LICENSE`, 'utf8').trim()
const path = name => readFileSync(`${from}/assets/regular/${name}.svg`, 'utf8').match(/<path d="([^"]+)"/)[1]
writeFileSync(new URL('../ui/icons.js', import.meta.url), `/* Phosphor Icons ${version}, https://phosphoricons.com. Written by scripts/icons.mjs.

${license}
*/
const ICONS = {
${names.map(n => `  '${n}': '${path(n)}',`).join('\n')}
}

const icon = name => \`<svg class="i" viewBox="0 0 256 256" fill="currentColor" aria-hidden="true"><path d="\${ICONS[name]}"/></svg>\`
`)
