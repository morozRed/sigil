# sigil.morozred.com

The Sigil landing page: a static Astro site served by Cloudflare Workers Static Assets.

The page is a single viewport with nothing to scroll: an empty Mac desktop with the pitch, the download and the GitHub link written on the wallpaper. **Play demo** (or a link to `/#demo`) hides the text, opens the app windows on the same desktop and plays a 49-second film. Exit Demo and the browser's Back button return to the pitch. In the film, someone is mid-sentence when coworkers and clients pile in, one more to-do list dies at its third line, Sigil catches all six requests, and the sentence gets finished. When the film ends the panel is live and visitors can type into it. Nothing they type is stored or sent.

During the demo, the star in the menu bar opens a menu with About, the download and GitHub links, and Pause, Skip and Replay. Space pauses, Esc skips to the end, and the arrow keys step between beats.

- `src/data/story.ts` is the screenplay: every word, and the second at which each window, banner, keystroke and pointer move happens.
- `src/components/Intro.astro` is the pitch. `Desktop.astro` draws the app windows, `Panel.astro` the Sigil panel (following `docs/design/summon.html`), `MenuBar.astro` the menu bar and its menu, `About.astro` the About window.
- `src/scripts/story.ts` sets everything on screen from the time `t` alone, pointer included, so pausing, jumping and replaying are safe. Open `/?t=25` to see one moment as a still.
- `src/styles/desktop.css` is laid out in macOS points. The script scales the screen to the viewport, and switches to a narrow arrangement of the same windows on portrait screens.
- Reduced-motion visitors get the finished desktop with the live panel and no autoplay. Without JavaScript the page is the pitch on the wallpaper.

`src/assets/wallpaper.jpg` was generated once with Seedream 5 Pro from a generic fjord-at-blue-hour prompt. The afternoon light is the same image graded in CSS. `public/og.png` is the page at `/?t=35.5`, captured at 1440 × 808.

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
