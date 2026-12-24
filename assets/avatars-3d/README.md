# On-Demand 3D Avatars (`assets/avatars-3d`)

Optional, ultra-lightweight `.vrm` 3D companion models for Personal Bots in `mahcode`.

**Important:** This directory intentionally lives **outside** `frontend/` and `crates/`. Models here are **not** bundled into the `mahcode` web build or binary — clients download them on demand from GitHub (or a user-configured URL) and cache them locally.

---

## Catalog

Machine-readable manifest: [`catalog.json`](./catalog.json)

| ID | File | Raw Size | Gzipped | Est. VRAM | Triangles | VRM Spec | License |
|---|---|---:|---:|---:|---:|---|---|
| `miku` | [`models/miku.vrm`](./models/miku.vrm) | ~399 KB | ~240 KB | ~5.9 MB | 41,347 | 0.x | VRoid Hub (`redistribution=allow`, `modification=allow`, `credit=necessary`) |

### Credits

- **Miku** by [Zero](https://hub.vroid.com/en/users/67421447), from [VRoid Hub](https://hub.vroid.com/en/characters/7206655312829254208/models/2776400212384515224). Modified: compressed and textures reduced.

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

## Loading & Animating in the Browser (Three.js + `three-vrm`)

Because optimized models use `EXT_meshopt_compression`, register `MeshoptDecoder` on `GLTFLoader` alongside `VRMLoaderPlugin`:

```ts
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { MeshoptDecoder } from 'three/addons/libs/meshopt_decoder.module.js';
import { VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm';
import { createVRMAnimationClip, VRMAnimationLoaderPlugin } from '@pixiv/three-vrm-animation';

const loader = new GLTFLoader();
loader.setMeshoptDecoder(MeshoptDecoder);
loader.register((parser) => new VRMLoaderPlugin(parser));
loader.register((parser) => new VRMAnimationLoaderPlugin(parser));

const gltf = await loader.loadAsync(modelUrl);
const vrm = gltf.userData.vrm;
VRMUtils.rotateVRM0(vrm); // No-op on VRM 1.0; rotates VRM 0.x to face +Z
scene.add(vrm.scene);
```

### Implementation notes for mahcode integration
- **Lazy-load Three.js:** Dynamically `import()` the 3D viewer only when a Personal Bot has a 3D avatar enabled so regular coding sessions pay zero JS bundle cost.
- **VRM 0.x vs VRM 1.0 normalized bone axes:**
  - `createVRMAnimationClip(vrmAnim, vrm)` handles VRM 0.x conjugation automatically for `.vrma` clips.
  - For procedural poses or shoulder-clearance offsets on normalized bones, conjugate X and Z when `vrm.meta?.metaVersion === '0'` (`const v0 = vrm.meta?.metaVersion === '0' ? -1 : 1`).
- **Preventing puffy-sleeve / skirt clipping:** Apply a small outward shoulder abduction offset (`~10°–14°`) around local Z using quaternion `premultiply` on `leftUpperArm` (`v0 * rad`) and `rightUpperArm` (`-v0 * rad`).
- **Mobile WebView hygiene:**
  - Always call `VRMUtils.deepDispose(vrm.scene)` when switching bots or unmounting.
  - Pause `requestAnimationFrame` when the tab/app is hidden (`document.hidden`).
  - Cap `renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2))` and keep transparent canvas (`alpha: true`, `setClearColor(0x000000, 0)`).

---

## Sourcing More Free Models & Animations
- **Models (`.vrm`):**
  - [VRoid Hub (Downloadable filter)](https://hub.vroid.com/en/models?is_downloadable=1) — check each model’s license before adding to a public repo (`redistribution=allow` required for public hosting; personal-only models can still be uploaded privately by users).
  - [BOOTH.pm (Free VRM)](https://booth.pm/en/search/VRM?max_price=0)
  - VRoid Studio (free desktop app to create & export custom `.vrm` models)
- **Animations (`.vrma`):**
  - Free `.vrma` packs on BOOTH (VRoid Project) and open-source VRM animation libraries (~100 KB per clip, reusable across all VRM avatars).
