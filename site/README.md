# Website

A static site in English (`/`) and German (`/de/`). It needs Node to build and has no packages.

```
node site/build.mjs serve     # http://localhost:4173, built again on every reload
node site/build.mjs           # into site/dist
```

| File | What it holds |
|---|---|
| `config.mjs` | Address of the site, version, downloads, repository, imprint |
| `src/text/en.mjs`, `de.mjs` | Every word. The build stops if one language has something the other lacks |
| `src/page.mjs`, `style.css` | Markup and look |
| `src/app.js` | Scrolling, controls, curve, choice of download |
| `src/show.js` | Plays the recorded DMX, turns channels into lamps, places the camera |
| `src/stage.js` | Draws the venue in WebGL 2 |
| `src/lang.js` | Sends German browsers from `/` to `/de/`, unless someone chose a language |
| `record.sh` | Makes screenshots and recorded lights anew from the real app |

## The stage

The lights are not a made-up animation. `crates/app/src/shots.rs` builds three rigs in Lichtwerk and
records the DMX of six cues, 8 seconds each, which repeat without a seam. `show.js` reads the channels
by address and turns pan and tilt back into degrees. `stage.js` draws the venue with them: beams in
haze, pools of light, reflections on the floor. It has no library and no 3D files; everything on the
stage is built from boxes, tubes and balls.

A `.scene` in the page names a camera (`data-shot`, see `shot()` in `show.js`) and a cue (`data-cue`).
Scrolling moves the camera from one to the next. On slow graphics the picture gets coarser by itself.
Without WebGL 2 or scripts the page shows `static/stage.webp` and leaves out the parts to try.
With reduced motion the lights stand still.

After changes to the opening scene, take `static/stage.webp` and `static/preview.jpg` (1200 x 630) anew.

## Look

Two states: show light (white on the dark venue) and house lights (black on grey, for reading).
Everything is set in Manrope. As in the app, white means that something is on.

## Cloudflare Pages

Build command `node site/build.mjs`, output folder `site/dist`. `_headers` sets a strict content
policy: no inline scripts or styles, nothing from other servers.

## At launch

In `config.mjs`: check `url`, `version` and the file names, set `released` and `repoPublic` to true,
fill in `imprint`. Then look at "Not in there yet" in both texts.
