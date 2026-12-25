import { defineConfig } from "vite";

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // In a browser the requests go to `cargo run -p numlex-shell --example serve`.
    proxy: { "/request": "http://127.0.0.1:1421" },
  },
  // The web views of macOS 12.3+ (Safari 15.4) and Linux (Chrome 105+).
  build: {
    target: ["safari15.4", "chrome105"],
    rollupOptions: {
      input: { main: "index.html", quick: "quick.html", guides: "quick-guides.html" },
    },
  },
});
