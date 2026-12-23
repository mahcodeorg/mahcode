"""Align one 3x2 expression sheet into a 1536x256 strip (PNG + WebP).

Usage: uv run --with pillow --with numpy python align.py <sheet> <slug>
Exit code 1 means the sheet failed the automatic checks: regenerate it.
"""
import os
import sys

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.abspath(__file__))
BG_COLOR = (18, 20, 26)
NAMES = ["idle", "blink", "thinking", "happy", "question", "sleepy"]
MAX_ERR = 9.0          # accepted robots score 1.3-5.2
MAX_SIZE_DRIFT = 0.08  # glow changes may alter head size slightly; accepted max was 0.065

def find_6_heads(arr, bg_rgb):
    """Find the 6 head bounding boxes on the FULL sheet via row/col projection gaps."""
    h, w = arr.shape[:2]
    dist = np.linalg.norm(arr - bg_rgb, axis=2)
    mask = dist > 26

    # Split into 2 rows using horizontal valley near middle
    row_sum = mask.sum(axis=1)
    y_split = int(np.argmin(row_sum[h // 3 : 2 * h // 3]) + h // 3)

    boxes = []
    for r_y0, r_y1 in [(0, y_split), (y_split, h)]:
        band = mask[r_y0:r_y1, :]
        col_sum = band.sum(axis=0)
        # Split into 3 columns using two valleys near 1/3 and 2/3
        x1 = int(np.argmin(col_sum[w // 5 : 2 * w // 5]) + w // 5)
        x2 = int(np.argmin(col_sum[3 * w // 5 : 4 * w // 5]) + 3 * w // 5)
        for c_x0, c_x1 in [(0, x1), (x1, x2), (x2, w)]:
            sub = mask[r_y0:r_y1, c_x0:c_x1]
            ys, xs = np.where(sub)
            bx0, bx1 = c_x0 + int(xs.min()), c_x0 + int(xs.max())
            by0, by1 = r_y0 + int(ys.min()), r_y0 + int(ys.max())
            boxes.append((bx0, by0, bx1, by1))
    return boxes

def align_sheet(src_path, out_path, slug):
    sheet = Image.open(src_path).convert("RGB")
    arr = np.array(sheet, dtype=np.float32)
    h, w = arr.shape[:2]
    bg_rgb = np.median(
        np.array([arr[8, 8], arr[8, w - 8], arr[h - 8, 8], arr[h - 8, w - 8]]),
        axis=0,
    )

    boxes = find_6_heads(arr, bg_rgb)
    # Build uniform square crop size around largest head + generous padding
    max_dim = max(max(b[2] - b[0], b[3] - b[1]) for b in boxes)
    pad = max(20, int(max_dim * 0.08))
    crop_size = max_dim + pad * 2

    # Extract each head centered by its own bbox onto a clean canvas
    centered = {}
    for name, (bx0, by0, bx1, by1) in zip(NAMES, boxes):
        canvas = np.broadcast_to(bg_rgb, (crop_size, crop_size, 3)).copy()
        hw, hh = bx1 - bx0 + 1, by1 - by0 + 1
        ox = (crop_size - hw) // 2
        oy = (crop_size - hh) // 2
        canvas[oy:oy + hh, ox:ox + hw] = arr[by0:by1 + 1, bx0:bx1 + 1]
        centered[name] = canvas

    # Fine template-match each head against idle (now only ±16px needed!)
    ref = centered["idle"]
    yy, xx = np.mgrid[0:crop_size, 0:crop_size]
    cx_m, cy_m = crop_size / 2.0, crop_size / 2.0
    vrx, vry = max_dim * 0.28, max_dim * 0.21
    inside_visor = ((xx - cx_m) / vrx) ** 2 + ((yy - (cy_m + max_dim * 0.05)) / vry) ** 2 < 1.0
    margin = 18
    tmpl_gray = ref[margin:-margin, margin:-margin].mean(axis=2)
    tmpl_mask = ~inside_visor[margin:-margin, margin:-margin]

    def refine_shift(target_arr):
        t_gray = target_arr.mean(axis=2)
        best_err, best = 1e18, (0, 0)
        for dy in range(-16, 17, 2):
            for dx in range(-16, 17, 2):
                sy0, sx0 = margin - dy, margin - dx
                patch = t_gray[sy0:sy0 + tmpl_gray.shape[0], sx0:sx0 + tmpl_gray.shape[1]]
                err = float(np.mean(np.abs(patch[tmpl_mask] - tmpl_gray[tmpl_mask])))
                if err < best_err:
                    best_err, best = err, (dx, dy)
        bdx, bdy = best
        for dy in range(bdy - 2, bdy + 3):
            for dx in range(bdx - 2, bdx + 3):
                sy0, sx0 = margin - dy, margin - dx
                if sy0 < 0 or sx0 < 0 or sy0 + tmpl_gray.shape[0] > crop_size or sx0 + tmpl_gray.shape[1] > crop_size:
                    continue
                patch = t_gray[sy0:sy0 + tmpl_gray.shape[0], sx0:sx0 + tmpl_gray.shape[1]]
                err = float(np.mean(np.abs(patch[tmpl_mask] - tmpl_gray[tmpl_mask])))
                if err < best_err:
                    best_err, best = err, (dx, dy)
        return best, best_err

    strip = Image.new("RGB", (256 * 6, 256), BG_COLOR)
    report, errs = [], []
    bg_target = np.array(BG_COLOR, dtype=np.float32)

    for i, name in enumerate(NAMES):
        frame = centered[name]
        if name == "idle":
            dx, dy, err = 0, 0, 0.0
            final = frame
        else:
            (dx, dy), err = refine_shift(frame)
            img = Image.fromarray(frame.astype(np.uint8))
            shifted = Image.new("RGB", (crop_size, crop_size), tuple(int(v) for v in bg_rgb))
            shifted.paste(img, (dx, dy))
            final = np.array(shifted, dtype=np.float32)

        report.append(f"{name[0]}:({dx:+d},{dy:+d})/{err:.1f}")
        errs.append(err)
        dist = np.linalg.norm(final - bg_rgb, axis=2)
        bg_blend = np.clip((dist - 10.0) / 14.0, 0.0, 1.0)[..., None]
        clean = bg_target * (1.0 - bg_blend) + final * bg_blend
        comp_img = Image.fromarray(np.clip(clean, 0, 255).astype(np.uint8))
        strip.paste(comp_img.resize((256, 256), Image.Resampling.LANCZOS), (i * 256, 0))

    strip.save(out_path, optimize=True)
    print(f"{slug}: " + " ".join(report))
    return strip, boxes, errs


def main():
    src, slug = sys.argv[1], sys.argv[2]
    png = os.path.join(ROOT, "strips", f"{slug}.png")
    strip, boxes, errs = align_sheet(src, png, slug)
    strip.save(os.path.join(ROOT, "strips", f"{slug}.webp"), quality=82, method=6)
    ws = [b[2] - b[0] for b in boxes]
    hs = [b[3] - b[1] for b in boxes]
    drift = max((max(v) - min(v)) / max(v) for v in (ws, hs))
    ok = max(errs) <= MAX_ERR and drift <= MAX_SIZE_DRIFT
    print(f"max_err={max(errs):.1f} size_drift={drift:.3f} -> {'PASS' if ok else 'FAIL'}")
    # Review image: all six frames at full size.
    strip.resize((1536, 256)).save(os.path.join(ROOT, "review", f"{slug}.png"))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
