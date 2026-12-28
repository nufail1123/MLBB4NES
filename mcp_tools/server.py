from __future__ import annotations

import fnmatch
import json
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path
from typing import Any

import cv2
import numpy as np
import UnityPy
from mcp.server.mcpserver import MCPServer
from PIL import Image

REPO_ROOT = Path(__file__).resolve().parent.parent
HERO_MAP_PATH = REPO_ROOT / "rules" / "hero_map.json"

mcp = MCPServer("mlbb-harness")


def _load_hero_map() -> dict[str, Any]:
    if not HERO_MAP_PATH.exists():
        raise FileNotFoundError(f"hero_map.json not found at {HERO_MAP_PATH}")
    with HERO_MAP_PATH.open("r", encoding="utf-8") as f:
        return json.load(f)


def _is_ignored_asset(rel_path: str, ignore_prefixes: list[str], ignore_paths: list[str]) -> bool:
    norm = rel_path.replace("\\", "/").lstrip("/")
    filename = Path(norm).name
    if any(filename.startswith(prefix) for prefix in ignore_prefixes):
        return True
    for ignored in ignore_paths:
        if ignored.endswith("/"):
            if norm.startswith(ignored) or f"/{ignored}" in f"/{norm}":
                return True
        elif ignored in norm:
            return True
    return False


def _matches_hero_pattern(filename: str, hero_id: str, patterns: list[str]) -> bool:
    for pat in patterns:
        expanded = pat.format(hero_id=hero_id)
        if fnmatch.fnmatch(filename, expanded) or fnmatch.fnmatch(Path(filename).name, expanded):
            return True
    return False


@mcp.tool()
def get_hero_info(hero_name: str) -> dict[str, Any]:
    """Ambil ID hero dan pola pencarian file dari rules/hero_map.json."""
    data = _load_hero_map()
    query = hero_name.strip().lower()
    heroes: dict[str, Any] = data.get("heroes", {})

    matched_key: str | None = None
    matched_entry: dict[str, Any] | None = None

    for key, entry in heroes.items():
        aliases = [str(a).lower() for a in entry.get("aliases", [])]
        if query == key.lower() or query == str(entry.get("id", "")).lower() or query in aliases:
            matched_key = key
            matched_entry = entry
            break

    if matched_entry is None:
        return {
            "found": False,
            "query": hero_name,
            "available_heroes": [
                {"key": k, "id": v.get("id"), "display_name": v.get("display_name")}
                for k, v in heroes.items()
            ],
            "error": f"Hero '{hero_name}' tidak ditemukan di hero_map.json.",
        }

    hero_id = str(matched_entry["id"])
    raw_patterns: dict[str, list[str]] = data.get("path_patterns", {})
    expanded_patterns = {
        folder: [pat.format(hero_id=hero_id) for pat in pats]
        for folder, pats in raw_patterns.items()
    }

    return {
        "found": True,
        "hero_key": matched_key,
        "hero_id": matched_entry["id"],
        "display_name": matched_entry.get("display_name", matched_key),
        "android_base_path": data.get("android_base_path"),
        "ignore_prefixes": data.get("ignore_prefixes", []),
        "ignore_paths": data.get("ignore_paths", []),
        "search_patterns": expanded_patterns,
        "sample_files": matched_entry.get("sample_files", {}),
    }


@mcp.tool()
def pull_hero_assets(hero_id: str, target_dir: str) -> dict[str, Any]:
    """Tarik aset 1 hero via adb pull berdasarkan pola ID hero dan filter duplikat (zzp1_/zzp2_)."""
    data = _load_hero_map()
    hero_id_str = str(hero_id).strip()
    base_remote = str(data.get("android_base_path", "")).rstrip("/")
    ignore_prefixes: list[str] = data.get("ignore_prefixes", ["zzp1_", "zzp2_", "zzp_"])
    ignore_paths: list[str] = data.get("ignore_paths", ["img/", "AStarPath/", "Tower"])
    path_patterns: dict[str, list[str]] = data.get("path_patterns", {})

    dest_root = Path(target_dir).resolve()
    dest_assets_root = dest_root / "dragon2017" / "assets"
    dest_assets_root.mkdir(parents=True, exist_ok=True)

    pulled_files: list[str] = []
    target_paths: list[str] = []
    astc_files: list[str] = []
    skipped_files: list[str] = []
    errors: list[str] = []
    seen_remote: set[str] = set()

    def _pull_one(remote_file: str) -> None:
        if remote_file in seen_remote:
            return
        seen_remote.add(remote_file)

        rel_to_assets = remote_file.removeprefix(base_remote).lstrip("/")
        if _is_ignored_asset(rel_to_assets, ignore_prefixes, ignore_paths):
            skipped_files.append(rel_to_assets)
            return

        local_file = dest_assets_root / rel_to_assets
        local_file.parent.mkdir(parents=True, exist_ok=True)

        pull_proc = subprocess.run(
            ["adb", "pull", remote_file, str(local_file)],
            capture_output=True,
            text=True,
            check=False,
        )
        if pull_proc.returncode == 0 and local_file.exists():
            pulled_files.append(str(local_file))
            target_paths.append(f"dragon2017/assets/{rel_to_assets}")
            if rel_to_assets.startswith("AstcInPack/"):
                astc_files.append(f"dragon2017/assets/{rel_to_assets}")
        else:
            errors.append(
                f"adb pull {remote_file}: {pull_proc.stderr.strip() or pull_proc.stdout.strip()}"
            )

    for rel_folder, patterns in path_patterns.items():
        clean_folder = rel_folder.strip("/")
        remote_folder = f"{base_remote}/{clean_folder}"

        ls_proc = subprocess.run(
            ["adb", "shell", "find", remote_folder, "-maxdepth", "2", "-type", "f"],
            capture_output=True,
            text=True,
            check=False,
        )
        if ls_proc.returncode != 0:
            err_msg = ls_proc.stderr.strip() or ls_proc.stdout.strip() or "adb shell find failed"
            if clean_folder.startswith("AstcInPack/") and "no such file or directory" in err_msg.lower():
                continue
            errors.append(f"{clean_folder}: {err_msg}")
            continue

        for line in ls_proc.stdout.splitlines():
            remote_file = line.strip()
            if not remote_file:
                continue
            rel_to_assets = remote_file.removeprefix(base_remote).lstrip("/")
            rel_to_folder = remote_file.removeprefix(remote_folder).lstrip("/")

            if _is_ignored_asset(rel_to_assets, ignore_prefixes, ignore_paths):
                skipped_files.append(rel_to_assets)
                continue

            if not _matches_hero_pattern(rel_to_folder, hero_id_str, patterns):
                continue

            _pull_one(remote_file)

            # For UI/android/ matches, also probe mirroring file under AstcInPack/UI/android/
            if clean_folder == "UI/android":
                astc_remote = f"{base_remote}/AstcInPack/UI/android/{rel_to_folder}"
                if astc_remote not in seen_remote:
                    chk = subprocess.run(
                        ["adb", "shell", "test", "-f", astc_remote],
                        capture_output=True,
                        text=True,
                        check=False,
                    )
                    if chk.returncode == 0:
                        _pull_one(astc_remote)

    return {
        "hero_id": hero_id_str,
        "target_dir": str(dest_root),
        "pulled_count": len(pulled_files),
        "pulled_files": pulled_files,
        "target_paths": target_paths,
        "astc_in_pack_count": len(astc_files),
        "astc_in_pack_files": astc_files,
        "skipped_duplicates_count": len(skipped_files),
        "errors": errors,
    }


def _extract_rect(rect_obj: Any) -> dict[str, float] | None:
    if rect_obj is None:
        return None
    return {
        "x": float(getattr(rect_obj, "x", 0.0)),
        "y": float(getattr(rect_obj, "y", 0.0)),
        "width": float(getattr(rect_obj, "width", 0.0)),
        "height": float(getattr(rect_obj, "height", 0.0)),
    }


def _sanitize_texture_name(name: str, path_id: int) -> str:
    cleaned = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", name.strip())
    return cleaned or f"tex_{path_id}"


@mcp.tool()
def extract_bundle(bundle_path: str, out_dir: str) -> dict[str, Any]:
    """Bongkar file .unity3d dengan UnityPy, ekspor daftar objek ke dump.json, dan ekspor Texture2D ke out_dir/textures/<name>.png."""
    src_path = Path(bundle_path).resolve()
    if not src_path.exists():
        raise FileNotFoundError(f"Bundle tidak ditemukan: {src_path}")

    out_path = Path(out_dir).resolve()
    out_path.mkdir(parents=True, exist_ok=True)
    textures_dir = out_path / "textures"

    env = UnityPy.load(str(src_path))
    target_types = {"Texture2D", "Sprite", "Mesh", "AnimationClip"}

    objects: list[dict[str, Any]] = []
    counts: dict[str, int] = {t: 0 for t in target_types}
    parse_errors: list[dict[str, Any]] = []
    exported_textures_count = 0
    used_texture_names: set[str] = set()

    for obj in env.objects:
        obj_type = obj.type.name
        if obj_type not in target_types:
            continue

        entry: dict[str, Any] = {
            "path_id": int(obj.path_id),
            "type": obj_type,
        }

        try:
            data = obj.read()
            entry["name"] = getattr(data, "m_Name", "") or ""

            if obj_type == "Texture2D":
                entry["width"] = int(getattr(data, "m_Width", 0))
                entry["height"] = int(getattr(data, "m_Height", 0))
                fmt = getattr(data, "m_TextureFormat", None)
                entry["format"] = str(fmt) if fmt is not None else None
                try:
                    textures_dir.mkdir(parents=True, exist_ok=True)
                    base_name = _sanitize_texture_name(entry["name"], entry["path_id"])
                    tex_name = base_name
                    if tex_name in used_texture_names:
                        tex_name = f"{base_name}_{entry['path_id']}"
                    used_texture_names.add(tex_name)
                    tex_path = textures_dir / f"{tex_name}.png"
                    data.image.save(tex_path)
                    entry["exported_image"] = str(tex_path)
                    exported_textures_count += 1
                except Exception as tex_exc:
                    parse_errors.append(
                        {
                            "path_id": entry["path_id"],
                            "type": obj_type,
                            "stage": "texture_export",
                            "error": str(tex_exc),
                        }
                    )
            elif obj_type == "Sprite":
                entry["rect"] = _extract_rect(getattr(data, "m_Rect", None))
                rd = getattr(data, "m_RD", None)
                if rd is not None:
                    entry["texture_rect"] = _extract_rect(getattr(rd, "textureRect", None))
                    tex_pptr = getattr(rd, "texture", None)
                    entry["texture_path_id"] = (
                        int(tex_pptr.path_id) if tex_pptr is not None else None
                    )
            elif obj_type == "Mesh":
                vertex_data = getattr(data, "m_VertexData", None)
                entry["vertex_count"] = int(getattr(vertex_data, "m_VertexCount", 0)) if vertex_data else 0
                submeshes = getattr(data, "m_SubMeshes", None)
                entry["submesh_count"] = len(submeshes) if submeshes is not None else 0
            elif obj_type == "AnimationClip":
                clip_settings = getattr(data, "m_MuscleClip", None)
                entry["sample_rate"] = float(getattr(data, "m_SampleRate", 0.0))
                if clip_settings is not None:
                    entry["stop_time"] = float(getattr(clip_settings, "m_StopTime", 0.0))

            counts[obj_type] += 1
            objects.append(entry)
        except Exception as exc:
            parse_errors.append({"path_id": int(obj.path_id), "type": obj_type, "error": str(exc)})

    dump_payload = {
        "bundle_file": src_path.name,
        "bundle_path": str(src_path),
        "counts": counts,
        "total_objects": len(objects),
        "textures_dir": str(textures_dir),
        "exported_textures_count": exported_textures_count,
        "objects": objects,
        "parse_errors": parse_errors,
    }

    dump_file = out_path / "dump.json"
    with dump_file.open("w", encoding="utf-8") as f:
        json.dump(dump_payload, f, indent=2, ensure_ascii=False)

    return {
        "bundle_file": src_path.name,
        "dump_json": str(dump_file),
        "textures_dir": str(textures_dir),
        "exported_textures_count": exported_textures_count,
        "counts": counts,
        "total_objects": len(objects),
        "parse_errors_count": len(parse_errors),
    }


@mcp.tool()
def repack_texture(bundle_path: str, image_path: str, path_id: int, out_bundle: str) -> dict[str, Any]:
    """Ganti isi Texture2D berdasarkan path_id asli (pertahankan dimensi & PathID) lalu simpan ke out_bundle."""
    src_bundle = Path(bundle_path).resolve()
    if not src_bundle.is_file():
        return {"ok": False, "error": f"Bundle tidak ditemukan: {src_bundle}"}

    src_image = Path(image_path).resolve()
    if not src_image.is_file():
        return {"ok": False, "error": f"File gambar tidak ditemukan: {src_image}"}

    target_id = int(path_id)
    env = UnityPy.load(str(src_bundle))
    target_obj = next((obj for obj in env.objects if int(obj.path_id) == target_id), None)

    if target_obj is None:
        return {"ok": False, "error": f"PathID {target_id} tidak ditemukan di {src_bundle.name}."}
    if target_obj.type.name != "Texture2D":
        return {
            "ok": False,
            "error": f"PathID {target_id} bertipe '{target_obj.type.name}', bukan 'Texture2D'.",
        }

    data = target_obj.read()
    orig_size = (int(data.m_Width), int(data.m_Height))

    with Image.open(src_image) as pil_img:
        new_img = pil_img.convert("RGBA")

    if new_img.size != orig_size:
        return {
            "ok": False,
            "error": (
                f"Dimensi gambar {new_img.size[0]}x{new_img.size[1]} tidak sesuai "
                f"dimensi asli Texture2D {orig_size[0]}x{orig_size[1]}."
            ),
        }

    data.image = new_img
    data.save()

    out_path = Path(out_bundle).resolve()
    out_path.parent.mkdir(parents=True, exist_ok=True)
    raw_bytes = env.file.save(packer="original")
    out_path.write_bytes(raw_bytes)

    return {
        "ok": True,
        "bundle_file": src_bundle.name,
        "out_bundle": str(out_path),
        "path_id": int(target_obj.path_id),
        "name": getattr(data, "m_Name", "") or "",
        "width": orig_size[0],
        "height": orig_size[1],
        "size_bytes": len(raw_bytes),
    }


def _hex_to_bgr(hex_color: str) -> tuple[int, int, int]:
    cleaned = hex_color.strip().lstrip("#")
    if not re.fullmatch(r"[0-9a-fA-F]{6}", cleaned):
        raise ValueError(f"Format warna hex tidak valid: '{hex_color}'. Gunakan #RRGGBB.")
    r = int(cleaned[0:2], 16)
    g = int(cleaned[2:4], 16)
    b = int(cleaned[4:6], 16)
    return (b, g, r)


@mcp.tool()
def recolor_textures(dir_path: str, target_hex: str) -> dict[str, Any]:
    """Ubah palet warna tekstur VFX di dir_path ke target_hex sambil menjaga dimensi asli."""
    target_dir = Path(dir_path).resolve()
    if not target_dir.is_dir():
        raise NotADirectoryError(f"Direktori tidak ditemukan: {target_dir}")

    bgr = _hex_to_bgr(target_hex)
    target_pixel = np.uint8([[list(bgr)]])
    target_hsv = cv2.cvtColor(target_pixel, cv2.COLOR_BGR2HSV)[0][0]
    target_hue = int(target_hsv[0])
    target_sat_scale = float(target_hsv[1]) / 255.0

    supported_exts = {".png", ".jpg", ".jpeg", ".tga", ".webp"}
    processed: list[dict[str, Any]] = []

    for img_path in sorted(target_dir.rglob("*")):
        if not img_path.is_file() or img_path.suffix.lower() not in supported_exts:
            continue

        with Image.open(img_path) as pil_img:
            orig_size = pil_img.size
            rgba_img = pil_img.convert("RGBA")
            arr = np.array(rgba_img)

        rgb = arr[:, :, :3]
        alpha = arr[:, :, 3]

        hsv = cv2.cvtColor(rgb, cv2.COLOR_RGB2HSV).astype(np.float32)
        visible_mask = alpha > 0
        mean_sat = float(hsv[:, :, 1][visible_mask].mean()) if np.any(visible_mask) else float(hsv[:, :, 1].mean())

        if mean_sat < 15.0:
            # Fallback multiply/tint for pure-white or grayscale alpha-mask VFX textures
            target_rgb = np.array([bgr[2], bgr[1], bgr[0]], dtype=np.float32)
            recolored_rgb = np.clip((rgb.astype(np.float32) / 255.0) * target_rgb, 0, 255).astype(np.uint8)
            recolor_mode = "multiply_tint"
        else:
            hsv[:, :, 0] = target_hue
            if target_sat_scale > 0:
                hsv[:, :, 1] = np.clip(hsv[:, :, 1] * (0.5 + 0.5 * target_sat_scale), 0, 255)
            recolored_rgb = cv2.cvtColor(hsv.astype(np.uint8), cv2.COLOR_HSV2RGB)
            recolor_mode = "hsv_shift"

        out_arr = np.dstack([recolored_rgb, alpha])
        out_img = Image.fromarray(out_arr, mode="RGBA")
        if out_img.size != orig_size:
            out_img = out_img.resize(orig_size, Image.Resampling.NEAREST)

        if img_path.suffix.lower() in {".jpg", ".jpeg"}:
            out_img.convert("RGB").save(img_path)
        else:
            out_img.save(img_path)

        processed.append(
            {
                "file": str(img_path),
                "width": orig_size[0],
                "height": orig_size[1],
                "mode": recolor_mode,
            }
        )

    return {
        "dir_path": str(target_dir),
        "target_hex": f"#{target_hex.strip().lstrip('#').upper()}",
        "processed_count": len(processed),
        "processed_files": processed,
    }


@mcp.tool()
def validate_and_pack(workspace_dir: str, zip_name: str) -> dict[str, Any]:
    """Validasi struktur dragon2017/assets/... dan nol file 0 KB, lalu kemas ke .zip."""
    ws_root = Path(workspace_dir).resolve()
    if not ws_root.is_dir():
        raise NotADirectoryError(f"Workspace tidak ditemukan: {ws_root}")

    if ws_root.name == "assets" and ws_root.parent.name == "dragon2017":
        assets_dir = ws_root
        archive_base = ws_root.parent.parent
    else:
        assets_dir = ws_root / "dragon2017" / "assets"
        archive_base = ws_root

    if not assets_dir.is_dir():
        return {
            "valid": False,
            "error": f"Struktur wajib 'dragon2017/assets/' tidak ditemukan di {ws_root}.",
        }

    data = _load_hero_map()
    ignore_prefixes: list[str] = data.get("ignore_prefixes", ["zzp1_", "zzp2_", "zzp_"])
    official_roots = tuple(
        sorted(
            {
                *(k.strip("/").replace("\\", "/") + "/" for k in data.get("path_patterns", {})),
                "AstcInPack/UI/android/",
            }
        )
    )

    all_files: list[Path] = [p for p in assets_dir.rglob("*") if p.is_file()]
    if not all_files:
        return {
            "valid": False,
            "error": "Tidak ada file di dalam dragon2017/assets/.",
        }

    zero_byte_files: list[str] = []
    duplicate_files: list[str] = []
    astc_files: list[str] = []
    recognized_paths: list[str] = []
    for file_path in all_files:
        rel = str(file_path.relative_to(archive_base)).replace("\\", "/")
        rel_to_assets = str(file_path.relative_to(assets_dir)).replace("\\", "/")
        if file_path.stat().st_size == 0:
            zero_byte_files.append(rel)
        if any(file_path.name.startswith(prefix) for prefix in ignore_prefixes):
            duplicate_files.append(rel)
        if rel_to_assets.startswith("AstcInPack/UI/android/"):
            astc_files.append(rel)
        if any(rel_to_assets.startswith(root) for root in official_roots):
            recognized_paths.append(rel)

    if zero_byte_files or duplicate_files:
        return {
            "valid": False,
            "zero_byte_files": zero_byte_files,
            "duplicate_files": duplicate_files,
            "error": "Validasi gagal: ditemukan file 0 KB atau file duplikat zzp.",
        }

    zip_filename = zip_name if zip_name.endswith(".zip") else f"{zip_name}.zip"
    zip_path = Path(zip_filename)
    if not zip_path.is_absolute():
        zip_path = ws_root / zip_path

    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for file_path in sorted(all_files):
            arcname = str(file_path.relative_to(archive_base)).replace("\\", "/")
            zf.write(file_path, arcname=arcname)

    return {
        "valid": True,
        "zip_path": str(zip_path),
        "packed_files_count": len(all_files),
        "astc_files_count": len(astc_files),
        "recognized_paths_count": len(recognized_paths),
        "zip_size_bytes": zip_path.stat().st_size,
    }


def _tail(text: str, limit: int = 8000) -> str:
    return text if len(text) <= limit else text[-limit:]


def _is_url(source: str) -> bool:
    return source.strip().lower().startswith(("http://", "https://"))


def _require_bin(name: str) -> str:
    path = shutil.which(name)
    if not path:
        raise FileNotFoundError(f"Executable '{name}' tidak ditemukan di PATH.")
    return path


@mcp.tool()
def extract_and_process_audio(source: str, mode: str, out_dir: str) -> dict[str, Any]:
    """Ekstrak audio (file lokal / URL yt-dlp), pisahkan stem via demucs, lalu normalisasi & trim via ffmpeg ke .wav.

    mode: 'vocals', 'bgm', 'sfx', atau 'raw'.
    Catatan: untuk mode 'sfx', demucs memecah 4 stem lalu menggabungkan 'other' + 'drums'.
    """
    norm_mode = mode.strip().lower()
    valid_modes = {"vocals", "bgm", "sfx", "raw"}
    if norm_mode not in valid_modes:
        return {
            "ok": False,
            "error": f"Mode '{mode}' tidak valid. Pilihan: {sorted(valid_modes)}.",
        }

    out_path = Path(out_dir).resolve()
    out_path.mkdir(parents=True, exist_ok=True)
    work_dir = out_path / "_audio_work"
    work_dir.mkdir(parents=True, exist_ok=True)

    try:
        ffmpeg_bin = _require_bin("ffmpeg")
    except FileNotFoundError as exc:
        return {"ok": False, "error": str(exc)}

    src = source.strip()
    if _is_url(src):
        yt_dlp_template = str(work_dir / "source.%(ext)s")
        dl_proc = subprocess.run(
            [
                sys.executable,
                "-m",
                "yt_dlp",
                "--no-playlist",
                "-x",
                "--audio-format",
                "wav",
                "-o",
                yt_dlp_template,
                src,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if dl_proc.returncode != 0:
            return {
                "ok": False,
                "stage": "yt-dlp",
                "returncode": dl_proc.returncode,
                "stderr": _tail(dl_proc.stderr),
            }
        downloaded = sorted(work_dir.glob("source.*"))
        if not downloaded:
            return {"ok": False, "stage": "yt-dlp", "error": "File hasil unduhan yt-dlp tidak ditemukan."}
        input_audio = downloaded[0]
        output_stem = "audio"
    else:
        input_audio = Path(src).resolve()
        if not input_audio.is_file():
            return {"ok": False, "error": f"File sumber tidak ditemukan: {input_audio}"}
        output_stem = input_audio.stem

    demucs_used = False
    stem_audio = input_audio

    if norm_mode != "raw":
        demucs_out = work_dir / "demucs"
        demucs_cmd = [
            sys.executable,
            "-m",
            "demucs",
            "-n",
            "htdemucs",
            "-o",
            str(demucs_out),
        ]
        if norm_mode in {"vocals", "bgm"}:
            demucs_cmd.extend(["--two-stems", "vocals"])
        demucs_cmd.append(str(input_audio))

        dm_proc = subprocess.run(demucs_cmd, capture_output=True, text=True, check=False)
        if dm_proc.returncode != 0:
            return {
                "ok": False,
                "stage": "demucs",
                "returncode": dm_proc.returncode,
                "stderr": _tail(dm_proc.stderr),
                "stdout": _tail(dm_proc.stdout),
            }

        stem_dir = demucs_out / "htdemucs" / input_audio.stem
        demucs_used = True

        if norm_mode == "vocals":
            stem_audio = stem_dir / "vocals.wav"
        elif norm_mode == "bgm":
            stem_audio = stem_dir / "no_vocals.wav"
        elif norm_mode == "sfx":
            other_wav = stem_dir / "other.wav"
            drums_wav = stem_dir / "drums.wav"
            if not other_wav.is_file() or not drums_wav.is_file():
                return {
                    "ok": False,
                    "stage": "demucs",
                    "error": f"Stem SFX tidak ditemukan di {stem_dir}.",
                }
            mixed_sfx = work_dir / f"{output_stem}_sfx_mix.wav"
            mix_proc = subprocess.run(
                [
                    ffmpeg_bin,
                    "-y",
                    "-i",
                    str(other_wav),
                    "-i",
                    str(drums_wav),
                    "-filter_complex",
                    "amix=inputs=2:duration=longest:normalize=0",
                    str(mixed_sfx),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            if mix_proc.returncode != 0:
                return {
                    "ok": False,
                    "stage": "ffmpeg-mix",
                    "returncode": mix_proc.returncode,
                    "stderr": _tail(mix_proc.stderr),
                }
            stem_audio = mixed_sfx

        if not stem_audio.is_file():
            return {"ok": False, "stage": "demucs", "error": f"Stem output tidak ditemukan: {stem_audio}"}

    final_wav = out_path / f"{output_stem}_{norm_mode}.wav"
    af_chain = "silenceremove=start_periods=1:start_silence=0.1:start_threshold=-50dB,loudnorm=I=-16:TP=-1.5:LRA=11"
    ff_proc = subprocess.run(
        [
            ffmpeg_bin,
            "-y",
            "-i",
            str(stem_audio),
            "-af",
            af_chain,
            "-ar",
            "48000",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            str(final_wav),
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if ff_proc.returncode != 0:
        return {
            "ok": False,
            "stage": "ffmpeg-normalize",
            "returncode": ff_proc.returncode,
            "stderr": _tail(ff_proc.stderr),
        }

    return {
        "ok": True,
        "source": src,
        "mode": norm_mode,
        "demucs_used": demucs_used,
        "stem_source": str(stem_audio),
        "output_wav": str(final_wav),
        "size_bytes": final_wav.stat().st_size if final_wav.exists() else 0,
    }


@mcp.tool()
def run_blender_script(script_path: str, args: list[str] | None = None) -> dict[str, Any]:
    """Jalankan skrip Blender (bpy) secara headless dan tangkap stdout/stderr."""
    try:
        blender_bin = _require_bin("blender")
    except FileNotFoundError as exc:
        return {"ok": False, "error": str(exc)}

    script = Path(script_path).resolve()
    if not script.is_file():
        return {"ok": False, "error": f"Skrip Blender tidak ditemukan: {script}"}

    script_args = [str(a) for a in (args or [])]
    cmd = [blender_bin, "--background", "--python", str(script), "--", *script_args]
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)

    return {
        "ok": proc.returncode == 0,
        "returncode": proc.returncode,
        "blender_bin": blender_bin,
        "script_path": str(script),
        "command": cmd,
        "stdout": _tail(proc.stdout),
        "stderr": _tail(proc.stderr),
    }


@mcp.tool()
def compile_unity_bundle(
    unity_path: str,
    project_dir: str,
    fbx_path: str,
    out_bundle: str,
) -> dict[str, Any]:
    """Jalankan Unity CLI (-batchmode -nographics -quit) secara aman untuk build asset bundle."""
    candidate = Path(unity_path)
    resolved_unity: str | None = None
    if candidate.is_file() and os.access(candidate, os.X_OK):
        resolved_unity = str(candidate.resolve())
    else:
        found = shutil.which(unity_path)
        if found:
            resolved_unity = found

    if not resolved_unity:
        return {
            "ok": False,
            "error": (
                f"Executable Unity Editor tidak ditemukan atau tidak executable: '{unity_path}'. "
                "Pastikan Unity sudah terpasang dan path benar."
            ),
        }

    proj = Path(project_dir).resolve()
    if not proj.is_dir():
        return {"ok": False, "error": f"Folder proyek Unity tidak ditemukan: {proj}"}

    fbx = Path(fbx_path).resolve()
    if not fbx.is_file():
        return {"ok": False, "error": f"File FBX tidak ditemukan: {fbx}"}

    bundle_out = Path(out_bundle).resolve()
    bundle_out.parent.mkdir(parents=True, exist_ok=True)
    log_file = bundle_out.parent / f"{bundle_out.stem}_unity_build.log"

    cmd = [
        resolved_unity,
        "-batchmode",
        "-nographics",
        "-quit",
        "-projectPath",
        str(proj),
        "-executeMethod",
        "MlbbHarness.BundleBuilder.BuildFromCli",
        "-fbxPath",
        str(fbx),
        "-outBundle",
        str(bundle_out),
        "-logFile",
        str(log_file),
    ]

    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)

    return {
        "ok": proc.returncode == 0,
        "returncode": proc.returncode,
        "command": cmd,
        "out_bundle": str(bundle_out),
        "bundle_exists": bundle_out.is_file(),
        "log_file": str(log_file),
        "stdout": _tail(proc.stdout),
        "stderr": _tail(proc.stderr),
    }


if __name__ == "__main__":
    mcp.run(transport="stdio")
