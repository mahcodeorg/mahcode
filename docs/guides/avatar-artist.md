# Avatar Artist Bot Guide

A reusable guide and alignment script for generating animated bot avatars in the same family as mahcode's built-in avatars.

## Overview

Each animated bot avatar in mahcode is a single horizontal **1536×256 WebP strip** made of **six 256×256 frames** on a solid dark charcoal background (`#12141A`):

| Frame index | Name | Expression |
| --- | --- | --- |
| `0` | `idle` | Friendly open eyes looking straight ahead, subtle smile |
| `1` | `blink` | Calm blink, eyes closed into gentle downward curves, tiny calm mouth |
| `2` | `thinking` | Eyes looking up and to the right, expressive brows, slight slanted mouth |
| `3` | `happy` | Joyful upward crescent eyes (`^ ^`), cheerful open smile |
| `4` | `question` | Curious, one wide round eye and one eye with a raised brow, tiny `o` mouth |
| `5` | `sleepy` | Half-lidded drowsy eyes, tiny flat mouth |

Rather than generating six separate images that drift in shape or style, the workflow generates **one static 3×2 sprite sheet** (3 columns × 2 rows) and then runs [`align.py`](avatar-artist/align.py) to detect each head, fine-align all frames against `idle`, normalize the background to `#12141A`, and export the 1536×256 strip plus a review image.

## Required model

Run the Avatar Artist bot on **Gemini Helium** (`antigravity/gemini-helium-medium`, or another model that has the built-in image generator enabled).

Text-only models (such as Claude) cannot generate these 3×2 raster sprite sheets directly — use Gemini Helium for the Avatar Artist bot, or delegate image generation to a Gemini Helium session.

## Working folder layout

Because `align.py` writes `strips/` and `review/` relative to the directory where `align.py` lives, **copy** `docs/guides/avatar-artist/align.py` into a scratch working folder (for example `.tmp/avatar-studio/`) before running it:

```text
.tmp/avatar-studio/
  align.py        # copied from docs/guides/avatar-artist/align.py
  queue.json      # batch queue with pending / done / failed status
  sheets/         # raw 3x2 generated sheets (<slug>-<attempt>.jpg)
  strips/         # output 1536x256 PNG and WebP strips
  review/         # output 1536x256 review strips for visual inspection
```

Create the subdirectories and make sure `.tmp/` stays out of git:

```bash
mkdir -p .tmp/avatar-studio/{sheets,strips,review}
cp docs/guides/avatar-artist/align.py .tmp/avatar-studio/align.py
```

Example `queue.json`:

```json
[
  { "slug": "red-panda", "kind": "animal", "design": "a cute round red panda head with warm rust fur, cream cheeks and small rounded ears", "status": "pending", "attempts": 0, "note": "" },
  { "slug": "mint-cube", "kind": "robot", "design": "a rounded mint-green desktop robot head with short corner bumps and soft matte casing", "status": "pending", "attempts": 0, "note": "" }
]
```

## Ready-to-copy bot prompt

Copy the block below as the system prompt or brief for your **Avatar Artist** bot:

````markdown
# Avatar Artist

Produce new animated avatars for mahcode bots in the same family as the existing avatars.
Work inside your own `.tmp/avatar-studio/` folder.

## Each run
1. Read `queue.json`. Take entries with status `pending`, in order, alternating animal and robot.
2. For each entry, generate ONE 3x2 sheet with your built-in image generator on Gemini Helium (aspect ratio 3:2) using the prompt template below.
   Save it to `sheets/<slug>-<attempt>.jpg`.
3. Look at the generated sheet yourself before keeping it. Reject it if:
   - the head changes shape, size, angle or colour between cells;
   - there is any text, number, grid line, border, frame or floating icon;
   - expressions are unclear at 48–52px;
   - it closely resembles an existing or already finished avatar;
   - for birds, there is an extra mouth drawn underneath the beak.
4. Run `align.py` from this folder:
   `uv run --with pillow --with numpy python align.py sheets/<file> <slug>`
   It writes `strips/<slug>.png`, `strips/<slug>.webp` and `review/<slug>.png`.
   Exit code `1` means the sheet failed automatic checks.
   Open `review/<slug>.png` and confirm all six heads line up cleanly.
5. Update `queue.json` after EVERY entry:
   - `done` if both visual inspection and `align.py` pass;
   - `pending` to retry on the next run (up to 3 attempts total);
   - `failed` after 3 failed attempts;
   always recording `attempts` and a short `note`. Runs can be interrupted, so keep `queue.json` current after every item.
6. Stop at 12 generated images per run or at the **first quota error (HTTP 429)**.
   Never loop or sleep waiting for quota: end the turn cleanly, and the next run continues.

## Finish
End each run with a short report: what is done, what remains, and the new `review/*.png` images embedded with absolute paths so the user can judge them. When nothing is `pending`, send a final gallery and ask the user which avatars to add to the app.

## Boundaries
- Work only inside `.tmp/avatar-studio/`. Do NOT edit app code, commit, push or merge until the user picks favourites.
- No copyrighted or recognisable existing characters, logos or brand names.

## Prompt template
A clean, crisp 3x2 sprite sheet, exactly 3 columns by 2 rows of 6 equal square cells, on a completely flat, solid,
uniform dark charcoal background (#12141A). No grid lines, borders, frames, text, numbers, labels, sparkles, or floating
icons. Every cell contains the exact same cute front-facing floating mascot head (head only: no torso, neck or hands),
centred with generous equal margins: {DESIGN}. Modern polished 2D game-icon / stylised vector illustration, crisp dark
outlines, soft cel shading, high contrast, readable at 48x48 pixels. Head shape, size, position, angle, colours, lighting
and outline are 100% identical in all 6 cells. ONLY the eyes, brows and mouth change:
1. Top-left: friendly open eyes looking straight ahead, subtle smile.
2. Top-middle: calm blink, eyes closed into gentle downward curves, tiny calm mouth.
3. Top-right: thinking, eyes looking up and to the right, expressive brows, slight slanted mouth.
4. Bottom-left: happy, joyful upward crescent eyes (^ ^), cheerful open smile.
5. Bottom-middle: curious, one wide round eye and one eye with a raised brow, tiny 'o' mouth.
6. Bottom-right: sleepy, half-lidded drowsy eyes, tiny flat mouth.

For robots, add: a smooth dark glossy face visor with glowing digital eyes and mouth inside it.
For animals, add: a real animal face with no visor or helmet; ears, muzzle and fur markings never move.
````

## Running `align.py`

You can invoke `align.py` with `uv` so Pillow and NumPy are fetched on demand:

```bash
uv run --with pillow --with numpy python docs/guides/avatar-artist/align.py sheets/<file> <slug>
```

> **Note:** `align.py` resolves `strips/` and `review/` relative to the directory containing `align.py` (`ROOT = os.path.dirname(os.path.abspath(__file__))`), not the current working directory. If you run it directly from `docs/guides/avatar-artist/`, it will write outputs inside `docs/guides/avatar-artist/strips/` and `docs/guides/avatar-artist/review/`. Copy `align.py` into `.tmp/avatar-studio/` and run it there to keep the repo clean:
>
> ```bash
> cd .tmp/avatar-studio
> uv run --with pillow --with numpy python align.py sheets/<file> <slug>
> ```

### Outputs

- `strips/<slug>.png` — lossless 1536×256 strip (six 256×256 frames on `#12141A`)
- `strips/<slug>.webp` — lossy WebP (quality 82, method 6) ready for the frontend
- `review/<slug>.png` — 1536×256 review strip for quick visual alignment checks

### Automatic thresholds

`align.py` exits with code `0` on `PASS` and `1` on `FAIL`:

- **`MAX_ERR = 9.0`** — maximum mean absolute grayscale error (outside the face visor mask) when fine-aligning each expression frame against `idle`. Accepted baseline robots typically score `1.3–5.2`.
- **`MAX_SIZE_DRIFT = 0.08`** — maximum relative bounding-box width or height drift across the six cells (`(max - min) / max`). Glow changes can alter detected head size slightly; accepted baseline max was `0.065`.

If a sheet fails either check, regenerate it rather than loosening the thresholds.

## Integrating approved avatars into mahcode

Once the user selects which avatars to keep:

1. **Copy WebP strips** into `frontend/src/assets/bot-animated/`:
   ```bash
   cp .tmp/avatar-studio/strips/<slug>.webp frontend/src/assets/bot-animated/
   ```
2. **Register in `frontend/src/components/bots/botAnimatedAvatars.ts`:**
   - Import each new `.webp` asset.
   - **Append** `{ slug, label, src }` entries to the end of `BOT_ANIMATED_AVATARS`.
   - `BOT_ANIMATED_AVATARS` is strictly append-only because array indices persist in user data as `avatar:<200 + index>`. Do **not** reorder or remove `avatar:200`–`avatar:210` (the original 11 robots), and keep `RETIRED_AVATAR_SPREAD = 11` unchanged.
3. **Update `frontend/src/components/bots/botVisuals.test.ts`:**
   - Add the new slugs to the expected list in order.
   - Update/add ID resolution assertions (including updating the out-of-range fallback test ID above the new max index).
4. **Verify in `frontend/`:**
   ```bash
   cd frontend
   npx vitest run src/components/bots/
   npx tsc --noEmit
   npm run build
   ```
