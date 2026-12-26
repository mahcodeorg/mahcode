# On-Demand 3D Avatars (`assets/avatars-3d`)

Optional, ultra-lightweight `.vrm` 3D companion models for Personal Bots in `mahcode`.

**Important:** This directory intentionally lives **outside** `frontend/` and `crates/`. Models here are **not** bundled into the `mahcode` web build or binary. The **daemon** downloads a model the first time a personal bot needs it, checks its size and SHA-256 against `catalog.json` (built into the binary), keeps it in `<data dir>/avatars-3d/` and serves it to every client at `GET /api/avatars-3d/<id>/model`. Only catalog ids can be requested. `MAHCODE_AVATARS_3D_URL` replaces the catalog's base URL (a mirror).

---

## Preview playground

Open [`playground.html`](./playground.html) in a browser to preview every avatar in `catalog.json` (plus drag-and-drop local `.vrm` files), inspect bones with `SkeletonHelper`, test moods and expressions, and play the 11 `.vrma` animation clips from [`vrma/`](./vrma/) (`Jump`, `Clapping`, `Goodbye`, `Relax`, `Thinking`, `LookAround`, `Blush`, `Sleepy`, `Surprised`, `Sad`, `Angry`):

```bash
python3 -m http.server 8765 -d assets/avatars-3d
# Open http://localhost:8765/playground.html
```

---

## Adding a character

1. Check the model's licence allows redistribution in a public repository; note the author and source page.
2. Shrink it (below) to `models/<id>.vrm`.
3. Add it to `catalog.json`: `id`, `name`, `file`, `author`, `source_url`, `size_bytes`, `sha256` (`sha256sum models/<id>.vrm`), `license`.
4. Make its small picture: `node scripts/screenshot-avatar-3d.mjs <id>` (needs Chrome and `npm ci` in `frontend/`). It writes `frontend/src/assets/avatars-3d/<id>.webp`, six mood frames like the 2D avatars. Look at it; `--head=0.9` zooms in, `--drop=0.05` moves the view down.
5. Rebuild the web app and the daemon, and add the credit here. `cargo test -p mahcode-server avatar3d` checks the size and checksum.

The pose and moods are made in code (`frontend/src/components/avatar3d/viewer/motion.ts`); no animation clips are used. Look at a new character in every mood: wide sleeves or skirts may need a different arm angle.

---

## Catalog

Machine-readable manifest: [`catalog.json`](./catalog.json)

| ID | File | Raw Size | Gzipped | Est. VRAM | Triangles | VRM Spec | License |
|---|---|---:|---:|---:|---:|---|---|
| `miku` | [`models/miku.vrm`](./models/miku.vrm) | ~399 KB | ~240 KB | ~5.9 MB | 41,347 | 0.x | VRoid Hub (`redistribution=allow`, `modification=allow`, `credit=necessary`) |
| `iro` | [`models/iro.vrm`](./models/iro.vrm) | ~377 KB | ~216 KB | ~4.7 MB | 41,173 | 1.0 | VRM 1.0 (`allowRedistribution=true`, `modification=allowModificationRedistribution`, `credit=unnecessary`, `commercialUsage=corporation`) |
| `haru` | [`models/haru.vrm`](./models/haru.vrm) | ~1.23 MB | ~955 KB | ~19.0 MB | 63,995 | 0.x | VRoid Hub (`redistribution=allow`, `modification=allow`, `credit=unnecessary`, `corporate_commercial_use=allow`) |

### Credits

- **Miku** by [Zero](https://hub.vroid.com/en/users/67421447), from [VRoid Hub](https://hub.vroid.com/en/characters/7206655312829254208/models/2776400212384515224). Modified: compressed and textures reduced.
- **Iro** by leeiro, under the [VRM 1.0 License](https://vrm.dev/licenses/1.0/). Modified: compressed and textures reduced.
- **Haru** by [NOFAL](https://hub.vroid.com/en/users/122911298), from [VRoid Hub](https://hub.vroid.com/en/users/122911298). Modified: compressed and textures reduced.

Every model needs its author and source page here and in `catalog.json`. The app must show the title and author with the avatar.

Direct on-demand raw URL pattern:
```text
https://raw.githubusercontent.com/mahcodeorg/mahcode/main/assets/avatars-3d/models/<id>.vrm
```

---

## Optimizing Any `.vrm` Model (`scripts/optimize-vrm.py`)

Raw VRoid Studio / VRoid Hub `.vrm` exports are typically **15–40 MB** on disk and unpack to **150–250+ MB** of GPU VRAM (which can crash mobile WebViews). Use [`scripts/optimize-vrm.py`](../../scripts/optimize-vrm.py) to shrink any VRM 0.x or VRM 1.0 model before adding it to this catalog or uploading it to a Personal Bot.

### Prerequisites
- Python 3.9+
- `ffmpeg` with `libwebp` support
- Node.js / `npx` (runs `gltfpack` automatically)

### Usage

```bash
# Default companion profile (~300px overlay: 256px WebP textures, meshopt compression, lossless mesh topology)
./scripts/optimize-vrm.py path/to/raw-avatar.vrm assets/avatars-3d/models/my-bot.vrm

# Higher texture detail for larger views (512px WebP, quality 82)
./scripts/optimize-vrm.py path/to/raw-avatar.vrm assets/avatars-3d/models/my-bot.vrm \
  --max-tex 512 --webp-quality 82
```

### What the optimizer does
1. **Strips unused morph targets** — keeps only the morph targets referenced by active VRM blendshapes/expressions (often removes 70%+ of unused VRoid face morphs).
2. **Applies `EXT_meshopt_compression` + vertex quantization** via `gltfpack` (`-cc -kn -km -ke -vp 12 -vt 10 -vn 8`) without mesh decimation by default (so layered clothing never pokes through skin).
3. **Deduplicates & resizes textures** to `<= 256px` (thumbnail `<= 64px`) and converts PNG/JPEG textures to WebP (`EXT_texture_webp`).
4. **Remaps & preserves VRM extensions** — humanoid bones, facial expressions/blendshapes, first-person metadata, and SpringBones (hair/clothing physics) remain intact for both VRM 0.x and VRM 1.0.

Benchmark on `miku.vrm`:
- **Before:** `20.24 MB` on disk, `~155 MB` uncompressed GPU VRAM
- **After:** **`398.6 KB`** raw / **`240 KB`** gzipped (**98.1% smaller**), **`~5.9 MB`** GPU VRAM

---

## Loading in the browser

The viewer is `frontend/src/components/avatar3d/viewer/viewer.ts` (three.js and `@pixiv/three-vrm`, loaded only when a character is shown). Things to keep in mind:

- Optimized models use `EXT_meshopt_compression`, so `MeshoptDecoder` is set on `GLTFLoader`. It is WebAssembly, and textures are unpacked through `blob:` URLs; the daemon's content security policy allows both.
- `VRMUtils.rotateVRM0` turns VRM 0.x models to face +Z. Their normalized bones also need X and Z conjugated.
- On switching bots: `VRMUtils.deepDispose`, `renderer.dispose()` and `forceContextLoss()`.

---

## Sourcing More Free Models & Animations
- **Models (`.vrm`):**
  - [VRoid Hub (Downloadable filter)](https://hub.vroid.com/en/models?is_downloadable=1) — check each model’s license before adding to a public repo (`redistribution=allow` required for public hosting; personal-only models can still be uploaded privately by users).
  - [BOOTH.pm (Free VRM)](https://booth.pm/en/search/VRM?max_price=0)
  - VRoid Studio (free desktop app to create & export custom `.vrm` models)
- **Animations (`.vrma`):**
  - Free `.vrma` packs on BOOTH (VRoid Project) and open-source VRM animation libraries (~100 KB per clip, reusable across all VRM avatars).
