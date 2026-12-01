# sigil.morozred.com

The Sigil landing page: a static Astro site served by Cloudflare Workers Static Assets.

The page ports the Pencil design "Landing" (`sigil.pen`, node `j5DlC`), an animated 1440 × 900 scene. Wide, landscape screens get the scene, scaled to fit. Phones, portrait tablets and no-JS visitors get the same copy as a normal flowing page, with a still of the panel. Reduced-motion visitors get the scene's last frame.

```sh
npm install          # if sharp fails its install check because Homebrew libvips is present:
                     # SHARP_IGNORE_GLOBAL_LIBVIPS=1 npm install
npm run dev          # http://localhost:4321
npm run build        # writes dist/
npm run preview      # serves dist/ with Astro
npm run preview:cf   # serves dist/ through wrangler, with the production 404 and slash handling
npm run deploy       # builds, then `wrangler deploy` to sigil.morozred.com
```

Deploying needs a Cloudflare login (`npx wrangler login`) on the account in `wrangler.jsonc`.
