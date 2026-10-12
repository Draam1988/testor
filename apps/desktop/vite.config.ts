import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Конфигурация под Tauri: фиксированный порт, без очистки экрана, чтобы видеть ошибки Rust.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: ["es2021", "safari15"],
    outDir: "dist",
  },
});
