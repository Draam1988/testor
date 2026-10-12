import { defineConfig } from "vite";
import preact from "@preact/preset-vite";

// Сайт ученика вшивается в Rust-часть (rust-embed) из папки dist.
// Цель — старые мобильные браузеры: Safari iOS 15+, Chrome Android 9+.
export default defineConfig({
  plugins: [preact()],
  build: {
    target: ["es2019", "safari13"],
    outDir: "dist",
    emptyOutDir: true,
  },
  server: {
    // В режиме разработки сайта API проксируется на запущенную программу.
    proxy: { "/api": "http://localhost:8765" },
  },
});
