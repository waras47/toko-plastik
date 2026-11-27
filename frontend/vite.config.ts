import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { SvelteKitPWA } from '@vite-pwa/sveltekit';

export default {
  plugins: [
    tailwindcss(),
    sveltekit(),
    SvelteKitPWA({
      registerType: 'autoUpdate',
      manifest: {
        name: 'Kasir Toko Plastik & Bahan Kue',
        short_name: 'Kasir Toko',
        description: 'Kasir, stok, dan kasbon yang tetap jalan tanpa internet',
        lang: 'id',
        theme_color: '#8d4b00',
        background_color: '#ffffff',
        display: 'standalone',
        start_url: '/',
        icons: [{ src: '/icon.svg', sizes: 'any', type: 'image/svg+xml', purpose: 'any' }]
      },
      // Foto produk ikut di-precache: tanpa ini katalog kehilangan gambar saat
      // internet toko mati dan semua kartu jatuh ke gambar bawaan.
      workbox: { globPatterns: ['**/*.{js,css,html,svg,ico,png,jpg,jpeg,webp,woff2}'] }
    })
  ],
  server: { proxy: { '/api': 'http://localhost:8080' } }
};
