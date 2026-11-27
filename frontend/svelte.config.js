import adapter from '@sveltejs/adapter-static';

export default {
  kit: {
    adapter: adapter({ fallback: 'index.html' }),
    // Semua halaman dirender di perangkat: tidak ada server Node, jadi tetap
    // jalan saat internet mati dan bisa dilayani langsung oleh API Rust.
    prerender: { entries: [] }
  }
};
