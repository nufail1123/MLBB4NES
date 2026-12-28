"""Headless Blender script for importing, scaling/decimating, and exporting FBX meshes.

Usage:
    blender --background --python mcp_tools/blender_retarget.py -- \
        --input model.glb --output out.fbx [--scale 1.0] [--decimate 1.0]
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import bpy


def _parse_args() -> argparse.Namespace:
    argv = sys.argv
    script_args = argv[argv.index("--") + 1 :] if "--" in argv else []
    parser = argparse.ArgumentParser(
        description="Import GLB/FBX, apply scale & optional decimate, and export FBX."
    )
    parser.add_argument("--input", required=True, help="Path to source .glb/.gltf/.fbx file")
    parser.add_argument("--output", required=True, help="Path to destination .fbx file")
    parser.add_argument("--scale", type=float, default=1.0, help="Uniform scale multiplier")
    parser.add_argument(
        "--decimate",
        type=float,
        default=1.0,
        help="Decimate ratio in (0, 1]. 1.0 disables decimation.",
    )
    return parser.parse_args(script_args)


def _clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)


def _import_model(src: Path) -> None:
    ext = src.suffix.lower()
    if ext in {".glb", ".gltf"}:
        bpy.ops.import_scene.gltf(filepath=str(src))
    elif ext == ".fbx":
        bpy.ops.import_scene.fbx(filepath=str(src))
    else:
        raise ValueError(f"Unsupported input format: {ext}. Expected .glb, .gltf, or .fbx.")


def _apply_scale_and_decimate(scale: float, decimate_ratio: float) -> list[str]:
    meshes = [obj for obj in bpy.context.scene.objects if obj.type == "MESH"]
    processed: list[str] = []

    bpy.ops.object.select_all(action="DESELECT")
    for obj in meshes:
        obj.select_set(True)
        bpy.context.view_layer.objects.active = obj

        if scale != 1.0:
            obj.scale = (obj.scale.x * scale, obj.scale.y * scale, obj.scale.z * scale)
            bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)

        if 0.0 < decimate_ratio < 1.0:
            mod = obj.modifiers.new(name="HarnessDecimate", type="DECIMATE")
            mod.ratio = decimate_ratio
            bpy.ops.object.modifier_apply(modifier=mod.name)

        obj.select_set(False)
        processed.append(obj.name)

    return processed


def _export_fbx(dst: Path) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.export_scene.fbx(
        filepath=str(dst),
        use_selection=True,
        apply_scale_options="FBX_SCALE_ALL",
        add_leaf_bones=False,
        bake_anim=True,
    )


def main() -> None:
    args = _parse_args()
    src = Path(args.input).resolve()
    dst = Path(args.output).resolve()

    if not src.is_file():
        raise FileNotFoundError(f"Input model not found: {src}")
    if args.scale <= 0.0:
        raise ValueError(f"Scale must be > 0, got {args.scale}")
    if not (0.0 < args.decimate <= 1.0):
        raise ValueError(f"Decimate ratio must be in (0, 1], got {args.decimate}")

    _clear_scene()
    _import_model(src)
    processed = _apply_scale_and_decimate(args.scale, args.decimate)
    _export_fbx(dst)

    print(
        f"[blender_retarget] OK input={src} output={dst} "
        f"scale={args.scale} decimate={args.decimate} meshes={len(processed)}"
    )


if __name__ == "__main__":
    main()
