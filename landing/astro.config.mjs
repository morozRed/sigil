// @ts-check

import sitemap from "@astrojs/sitemap";
import { defineConfig } from "astro/config";

// https://astro.build/config
export default defineConfig({
  site: "https://sigil.morozred.com",
  output: "static",
  cacheDir: "./.astro",
  trailingSlash: "never",
  integrations: [sitemap()],
  // Safari before 18 only knows -webkit-backdrop-filter, which the default targets strip.
  vite: { build: { cssTarget: ["safari16", "chrome111", "firefox126"] } },
});
