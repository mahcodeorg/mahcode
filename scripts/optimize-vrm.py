#!/usr/bin/env python3
"""Shrink any VRM 0.x or VRM 1.0 avatar for lightweight browser & mobile rendering.

Typical result: 20 MB (~155 MB VRAM) -> ~400 KB raw / ~240 KB gzipped (~6 MB VRAM)
with zero mesh holes and full preservation of humanoid bones, SpringBones, and active
facial blendshapes/expressions.

Pipeline:
  1. Strips unused morph targets not referenced by active VRM blendShapes/expressions
  2. Runs `gltfpack` with EXT_meshopt_compression + vertex quantization (lossless topology by default)
  3. Deduplicates embedded textures, downscales to <= --max-tex (default 256px), encodes as WebP
  4. Re-attaches & remaps the VRM 0.x (`VRM`) or VRM 1.0 (`VRMC_vrm` + `VRMC_springBone`) extensions

Requirements:
  - Python 3.9+
  - ffmpeg with libwebp (`ffmpeg -encoders | grep libwebp`)
  - Node.js / npx (uses `gltfpack`, cached automatically by npx)

Usage:
  ./scripts/optimize-vrm.py input.vrm output.vrm
  ./scripts/optimize-vrm.py input.vrm output.vrm --max-tex 512 --webp-quality 82
"""

import argparse
import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile


def png_size(raw: bytes) -> tuple[int, int]:
    if raw[:8] == b"\x89PNG\r\n\x1a\n":
        return struct.unpack(">II", raw[16:24])
    if raw[:2] == b"\xff\xd8":
        idx = 2
        while idx < len(raw) - 9:
            if raw[idx] != 0xFF:
                break
            marker = raw[idx + 1]
            seglen = struct.unpack(">H", raw[idx + 2 : idx + 4])[0]
            if marker in (0xC0, 0xC1, 0xC2):
                h, w = struct.unpack(">HH", raw[idx + 5 : idx + 9])
                return w, h
            idx += 2 + seglen
    return 0, 0


def convert_to_webp(
    raw: bytes, max_dim: int, quality: int, workdir: str, idx: int
) -> tuple[bytes, int, int]:
    in_path = os.path.join(workdir, f"in_{idx}.bin")
    out_path = os.path.join(workdir, f"out_{idx}.webp")
    with open(in_path, "wb") as f:
        f.write(raw)

    w, h = png_size(raw)
    if w == 0 or h == 0:
        w, h = max_dim, max_dim
    scale = min(1.0, max_dim / max(w, h))
    nw = max(2, int(round(w * scale)) & ~1)
    nh = max(2, int(round(h * scale)) & ~1)
    if w <= 16 and h <= 16:
        nw, nh = w, h

    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            in_path,
            "-vf",
            f"scale={nw}:{nh}:flags=lanczos",
            "-c:v",
            "libwebp",
            "-quality",
            str(quality),
            "-compression_level",
            "6",
            out_path,
        ],
        check=True,
    )
    with open(out_path, "rb") as f:
        out = f.read()
    os.remove(in_path)
    os.remove(out_path)
    return out, nw, nh


def read_glb(path: str) -> tuple[dict, bytes]:
    with open(path, "rb") as f:
        magic, version, _ = struct.unpack("<4sII", f.read(12))
        if magic != b"glTF" or version != 2:
            raise ValueError(f"{path} is not a valid glTF 2.0 / VRM binary file")
        jl, _ = struct.unpack("<I4s", f.read(8))
        gltf = json.loads(f.read(jl))
        bl, _ = struct.unpack("<I4s", f.read(8))
        bdata = f.read(bl)
    return gltf, bdata


def write_glb(path: str, gltf: dict, bdata: bytes) -> None:
    bpad = (-len(bdata)) % 4
    if bpad:
        bdata = bdata + b"\x00" * bpad
    if gltf.get("buffers") and len(gltf["buffers"]) > 1:
        gltf["buffers"][0] = {"byteLength": len(bdata)}
    else:
        gltf["buffers"] = [{"byteLength": len(bdata)}]
    jbytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
    jpad = (-len(jbytes)) % 4
    if jpad:
        jbytes += b" " * jpad
    total = 12 + 8 + len(jbytes) + 8 + len(bdata)
    with open(path, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total))
        f.write(struct.pack("<I4s", len(jbytes), b"JSON"))
        f.write(jbytes)
        f.write(struct.pack("<I4s", len(bdata), b"BIN\x00"))
        f.write(bdata)


def uniquify(items: list[dict], prefix: str) -> None:
    seen: dict[str, int] = {}
    for i, it in enumerate(items):
        base = it.get("name") or f"{prefix}_{i}"
        if base in seen:
            seen[base] += 1
            it["name"] = f"{base}__dup{seen[base]}"
        else:
            seen[base] = 0
            it["name"] = base


def strip_unused_morphs_vrm0(gltf: dict, vrm0: dict) -> None:
    used_by_mesh: dict[int, set[int]] = {}
    for g in vrm0.get("blendShapeMaster", {}).get("blendShapeGroups", []):
        for b in g.get("binds", []):
            used_by_mesh.setdefault(b["mesh"], set()).add(b["index"])

    morph_remap: dict[int, dict[int, int]] = {}
    for mi, m in enumerate(gltf.get("meshes", [])):
        used_sorted = sorted(used_by_mesh.get(mi, set()))
        morph_remap[mi] = {old_i: new_i for new_i, old_i in enumerate(used_sorted)}
        for p in m.get("primitives", []):
            if "targets" in p:
                p["targets"] = [p["targets"][i] for i in used_sorted if i < len(p["targets"])]
                if not p["targets"]:
                    p.pop("targets")
        if "weights" in m:
            m["weights"] = [m["weights"][i] for i in used_sorted if i < len(m["weights"])]
            if not m["weights"]:
                m.pop("weights")
        if "extras" in m and "targetNames" in m["extras"]:
            tn = m["extras"]["targetNames"]
            m["extras"]["targetNames"] = [tn[i] for i in used_sorted if i < len(tn)]

    for g in vrm0.get("blendShapeMaster", {}).get("blendShapeGroups", []):
        for b in g.get("binds", []):
            b["index"] = morph_remap[b["mesh"]][b["index"]]


def strip_unused_morphs_vrm1(gltf: dict, vrm1: dict) -> None:
    used_by_mesh: dict[int, set[int]] = {}
    nodes = gltf.get("nodes", [])
    exprs = vrm1.get("expressions", {})
    all_exprs = list(exprs.get("preset", {}).values()) + list(exprs.get("custom", {}).values())
    for exp in all_exprs:
        for b in exp.get("morphTargetBinds", []):
            nidx = b.get("node")
            if nidx is not None and 0 <= nidx < len(nodes) and "mesh" in nodes[nidx]:
                used_by_mesh.setdefault(nodes[nidx]["mesh"], set()).add(b["index"])

    morph_remap: dict[int, dict[int, int]] = {}
    for mi, m in enumerate(gltf.get("meshes", [])):
        used_sorted = sorted(used_by_mesh.get(mi, set()))
        morph_remap[mi] = {old_i: new_i for new_i, old_i in enumerate(used_sorted)}
        for p in m.get("primitives", []):
            if "targets" in p:
                p["targets"] = [p["targets"][i] for i in used_sorted if i < len(p["targets"])]
                if not p["targets"]:
                    p.pop("targets")
        if "weights" in m:
            m["weights"] = [m["weights"][i] for i in used_sorted if i < len(m["weights"])]
            if not m["weights"]:
                m.pop("weights")
        if "extras" in m and "targetNames" in m["extras"]:
            tn = m["extras"]["targetNames"]
            m["extras"]["targetNames"] = [tn[i] for i in used_sorted if i < len(tn)]

    for exp in all_exprs:
        for b in exp.get("morphTargetBinds", []):
            nidx = b.get("node")
            if nidx is not None and 0 <= nidx < len(nodes) and "mesh" in nodes[nidx]:
                mi = nodes[nidx]["mesh"]
                b["index"] = morph_remap[mi][b["index"]]


def optimize_vrm(
    src_path: str,
    dst_path: str,
    max_tex: int = 256,
    thumb_dim: int = 64,
    webp_quality: int = 75,
    simplify: float = 1.0,
) -> None:
    orig_size = os.path.getsize(src_path)
    gltf, bdata = read_glb(src_path)
    exts = gltf.get("extensions", {})
    vrm0 = exts.get("VRM")
    vrm1 = exts.get("VRMC_vrm")
    spring1 = exts.get("VRMC_springBone")

    if not vrm0 and not vrm1:
        raise ValueError("Input file does not contain a VRM 0.x ('VRM') or VRM 1.0 ('VRMC_vrm') extension")

    uniquify(gltf.get("nodes", []), "__node")
    uniquify(gltf.get("meshes", []), "__mesh")
    uniquify(gltf.get("materials", []), "__mat")

    orig_node_names = [n["name"] for n in gltf.get("nodes", [])]
    orig_mesh_names = [m["name"] for m in gltf.get("meshes", [])]

    if vrm0:
        strip_unused_morphs_vrm0(gltf, vrm0)
    elif vrm1:
        strip_unused_morphs_vrm1(gltf, vrm1)

    dst_dir = os.path.dirname(os.path.abspath(dst_path))
    os.makedirs(dst_dir, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".vrm-opt-", dir=dst_dir) as workdir:
        stage1 = os.path.join(workdir, "stage1.glb")
        stage2 = os.path.join(workdir, "stage2.glb")
        write_glb(stage1, gltf, bdata)

        cmd = [
            "npx",
            "--yes",
            "gltfpack",
            "-i",
            stage1,
            "-o",
            stage2,
            "-cc",
            "-kn",
            "-km",
            "-ke",
            "-vp",
            "12",
            "-vt",
            "10",
            "-vn",
            "8",
        ]
        if 0.0 < simplify < 1.0:
            cmd.extend(["-si", str(simplify), "-slb"])
        subprocess.run(cmd, check=True)

        g2, b2 = read_glb(stage2)
        bvs2 = g2["bufferViews"]
        imgs2 = g2.get("images", [])
        img_bv_set = {im["bufferView"] for im in imgs2 if "bufferView" in im}

        new_bin = bytearray()
        new_bvs: list[dict] = []
        old_to_new_bv: dict[int, int] = {}

        def append_bytes(data: bytes) -> int:
            pad = (-len(new_bin)) % 4
            if pad:
                new_bin.extend(b"\x00" * pad)
            off = len(new_bin)
            new_bin.extend(data)
            return off

        for i, bv in enumerate(bvs2):
            if i in img_bv_set:
                continue
            nbv = json.loads(json.dumps(bv))
            mext = nbv.get("extensions", {}).get("EXT_meshopt_compression")
            if mext is not None:
                moff = mext.get("byteOffset", 0)
                mlen = mext["byteLength"]
                chunk = b2[moff : moff + mlen]
                mext["buffer"] = 0
                mext["byteOffset"] = append_bytes(chunk)
            else:
                off = bv.get("byteOffset", 0)
                chunk = b2[off : off + bv["byteLength"]]
                nbv["buffer"] = 0
                nbv["byteOffset"] = append_bytes(chunk)
            old_to_new_bv[i] = len(new_bvs)
            new_bvs.append(nbv)

        for acc in g2.get("accessors", []):
            if "bufferView" in acc:
                acc["bufferView"] = old_to_new_bv[acc["bufferView"]]
            if "sparse" in acc:
                sp = acc["sparse"]
                sp["indices"]["bufferView"] = old_to_new_bv[sp["indices"]["bufferView"]]
                sp["values"]["bufferView"] = old_to_new_bv[sp["values"]["bufferView"]]

        new_images: list[dict] = []
        hash_map: dict[tuple[str, int], int] = {}
        old_to_new_img: dict[int, int] = {}
        img_bytes_total = 0
        vram_total = 0

        for i, im in enumerate(imgs2):
            bv = bvs2[im["bufferView"]]
            raw = b2[bv.get("byteOffset", 0) : bv.get("byteOffset", 0) + bv["byteLength"]]
            is_thumb = im.get("name", "").lower() == "thumbnail"
            max_d = thumb_dim if is_thumb else max_tex
            key = (hashlib.sha256(raw).hexdigest(), max_d)
            if key in hash_map:
                old_to_new_img[i] = hash_map[key]
                continue
            wb, nw, nh = convert_to_webp(raw, max_d, webp_quality, workdir, i)
            img_bytes_total += len(wb)
            vram_total += nw * nh * 4
            nbv_idx = len(new_bvs)
            new_bvs.append({"buffer": 0, "byteOffset": append_bytes(wb), "byteLength": len(wb)})
            nidx = len(new_images)
            nim: dict = {"bufferView": nbv_idx, "mimeType": "image/webp"}
            if "name" in im:
                nim["name"] = im["name"]
            new_images.append(nim)
            hash_map[key] = nidx
            old_to_new_img[i] = nidx

        g2["images"] = new_images
        g2["bufferViews"] = new_bvs
        for tex in g2.get("textures", []):
            if "source" in tex:
                ns = old_to_new_img[tex["source"]]
                tex["source"] = ns
                tex.setdefault("extensions", {})["EXT_texture_webp"] = {"source": ns}

        node_map = {n.get("name"): i for i, n in enumerate(g2.get("nodes", [])) if n.get("name")}
        mesh_map = {m.get("name"): i for i, m in enumerate(g2.get("meshes", [])) if m.get("name")}

        def map_node(old_i):
            if old_i is None or old_i < 0 or old_i >= len(orig_node_names):
                return old_i
            return node_map.get(orig_node_names[old_i], old_i)

        def map_mesh(old_i):
            if old_i is None or old_i < 0 or old_i >= len(orig_mesh_names):
                return old_i
            return mesh_map.get(orig_mesh_names[old_i], old_i)

        def map_mesh_node(old_i):
            ni = map_node(old_i)
            nodes2 = g2.get("nodes", [])
            if ni is not None and 0 <= ni < len(nodes2) and "mesh" not in nodes2[ni]:
                for ch in nodes2[ni].get("children", []):
                    if 0 <= ch < len(nodes2) and "mesh" in nodes2[ch]:
                        return ch
            return ni

        exts_used = set(g2.get("extensionsUsed", []))
        exts_used.add("EXT_texture_webp")

        if vrm0:
            for b in vrm0.get("humanoid", {}).get("humanBones", []):
                if "node" in b:
                    b["node"] = map_node(b["node"])
            fp = vrm0.get("firstPerson", {})
            if "firstPersonBone" in fp:
                fp["firstPersonBone"] = map_node(fp["firstPersonBone"])
            for ma in fp.get("meshAnnotations", []):
                if "mesh" in ma:
                    ma["mesh"] = map_mesh(ma["mesh"])
            for g in vrm0.get("blendShapeMaster", {}).get("blendShapeGroups", []):
                for b in g.get("binds", []):
                    b["mesh"] = map_mesh(b["mesh"])
            sa = vrm0.get("secondaryAnimation", {})
            for bg in sa.get("boneGroups", []):
                if "center" in bg and bg["center"] is not None and bg["center"] >= 0:
                    bg["center"] = map_node(bg["center"])
                bg["bones"] = [map_node(n) for n in bg.get("bones", [])]
            for cg in sa.get("colliderGroups", []):
                if "node" in cg:
                    cg["node"] = map_node(cg["node"])
            if "texture" in vrm0.get("meta", {}) and vrm0["meta"]["texture"] >= len(g2.get("textures", [])):
                vrm0["meta"].pop("texture", None)
            vrm0.pop("materialProperties", None)
            g2.setdefault("extensions", {})["VRM"] = vrm0
            exts_used.add("VRM")

        if vrm1:
            for bone in vrm1.get("humanoid", {}).get("humanBones", {}).values():
                if "node" in bone:
                    bone["node"] = map_node(bone["node"])
            exprs = vrm1.get("expressions", {})
            for exp in list(exprs.get("preset", {}).values()) + list(exprs.get("custom", {}).values()):
                for b in exp.get("morphTargetBinds", []):
                    if "node" in b:
                        b["node"] = map_mesh_node(b["node"])
            for ma in vrm1.get("firstPerson", {}).get("meshAnnotations", []):
                if "node" in ma:
                    ma["node"] = map_mesh_node(ma["node"])
            if "thumbnailImage" in vrm1.get("meta", {}) and vrm1["meta"]["thumbnailImage"] >= len(new_images):
                vrm1["meta"].pop("thumbnailImage", None)
            g2.setdefault("extensions", {})["VRMC_vrm"] = vrm1
            exts_used.add("VRMC_vrm")

        if spring1:
            for col in spring1.get("colliders", []):
                if "node" in col:
                    col["node"] = map_node(col["node"])
            for sp in spring1.get("springs", []):
                if "center" in sp and sp["center"] is not None:
                    sp["center"] = map_node(sp["center"])
                for j in sp.get("joints", []):
                    if "node" in j:
                        j["node"] = map_node(j["node"])
            g2.setdefault("extensions", {})["VRMC_springBone"] = spring1
            exts_used.add("VRMC_springBone")

        g2["extensionsUsed"] = sorted(exts_used)

        os.makedirs(os.path.dirname(os.path.abspath(dst_path)), exist_ok=True)
        write_glb(dst_path, g2, bytes(new_bin))

    final_size = os.path.getsize(dst_path)
    tris = sum(
        g2["accessors"][p["indices"]]["count"] // 3
        for m in g2.get("meshes", [])
        for p in m.get("primitives", [])
        if "indices" in p
    )
    print(f"Original:  {orig_size/1024/1024:.2f} MB")
    print(f"Optimized: {final_size/1024:.1f} KB ({final_size/1024/1024:.2f} MB) — {100*(1 - final_size/orig_size):.1f}% smaller")
    print(f"  Triangles: {tris:,}")
    print(f"  Images:    {img_bytes_total/1024:.1f} KB ({len(new_images)} unique WebP <= {max_tex}px)")
    print(f"  Est VRAM:  ~{vram_total*1.33/1024/1024:.1f} MB (with mipmaps)")


def main() -> None:
    parser = argparse.ArgumentParser(description="Optimize VRM 0.x / 1.0 avatars for web & mobile.")
    parser.add_argument("input", help="Path to source .vrm file")
    parser.add_argument("output", help="Path to write optimized .vrm file")
    parser.add_argument("--max-tex", type=int, default=256, help="Max texture dimension in px (default: 256)")
    parser.add_argument("--thumb-dim", type=int, default=64, help="Max thumbnail dimension in px (default: 64)")
    parser.add_argument("--webp-quality", type=int, default=75, help="WebP quality 1-100 (default: 75)")
    parser.add_argument(
        "--simplify",
        type=float,
        default=1.0,
        help="Optional triangle simplification ratio in (0, 1); default 1.0 (disabled to prevent clothing poke-through)",
    )
    args = parser.parse_args()
    optimize_vrm(
        args.input,
        args.output,
        max_tex=args.max_tex,
        thumb_dim=args.thumb_dim,
        webp_quality=args.webp_quality,
        simplify=args.simplify,
    )


if __name__ == "__main__":
    main()
