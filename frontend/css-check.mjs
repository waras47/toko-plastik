// Periksa app.css benar-benar bisa dikompilasi Tailwind, termasuk semua kelas
// yang dipakai berkas .svelte. svelte-check tidak menyentuh CSS, jadi
// kesalahan @apply hanya ketahuan di sini atau saat vite build.
// Jalankan: node css-check.mjs
import { readFileSync, readdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { compile } from 'tailwindcss';

function berkas(dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = path.join(dir, n);
    return statSync(p).isDirectory() ? berkas(p) : /\.(svelte|html|ts)$/.test(p) ? [p] : [];
  });
}

const kandidat = new Set();
for (const f of berkas('src')) {
  for (const m of readFileSync(f, 'utf8').matchAll(/class="([^"]*)"/g)) {
    for (const c of m[1].split(/[\s{}'`?:]+/)) if (c && !c.includes('$')) kandidat.add(c);
  }
}

const compiler = await compile(readFileSync('src/app.css', 'utf8'), {
  base: process.cwd(),
  loadStylesheet: async (id, base) => {
    const file =
      id === 'tailwindcss'
        ? path.join(process.cwd(), 'node_modules/tailwindcss/index.css')
        : path.join(base, id);
    return { base: path.dirname(file), content: readFileSync(file, 'utf8'), path: file };
  }
});

const css = compiler.build([...kandidat]);
console.log(`OK · ${kandidat.size} kelas, ${css.length} bytes CSS`);
