#!/usr/bin/env python3
"""《圣骑士塞尔西娅》iOS (TrollStore) PCK 导出、3 秒热打包与合规硬检工具。"""

from __future__ import annotations

import argparse
import json
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

REQUIRED_ENTITLEMENTS = [
    "get-task-allow",
    "com.apple.developer.kernel.increased-memory-limit",
    "com.apple.developer.kernel.extended-virtual-addressing",
]

# 允许内嵌开源字体 NotoSansSC-Regular.otf，严禁原盘封包/音频/旧标志/静态库/PC可执行文件/临时元数据入壳
FORBIDDEN_IPA_EXTS = {
    ".odn",
    ".lst",
    ".ogg",
    ".wav",
    ".ttf",
    ".dll",
    ".exe",
    ".bat",
    ".rs",
    ".pfs",
    ".arc",
    ".ogv",
    ".dat",
    ".import",
    ".a",
}

FORBIDDEN_PCK_EXTS = {
    ".odn",
    ".dll",
    ".exe",
    ".bat",
    ".rs",
    ".pfs",
    ".arc",
    ".ogv",
    ".dat",
    ".a",
}

FORBIDDEN_NAMES = {
    "flag.odn",
    "system.odn",
    "uif_config.json",
    "winmm.dll",
    "system.ini",
    "val-0034(dl).exe",
    ".ds_store",
    "thumbs.db",
}

SKIP_ZIP_NAMES = {".DS_Store", "Thumbs.db"}
MAX_IPA_SIZE_MB = 100.0


def run_cmd(cmd: list[str], cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if proc.returncode != 0:
        raise RuntimeError(
            f"命令执行失败 ({proc.returncode}): {' '.join(cmd)}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def _resolve_ldid(explicit: str | None) -> str | None:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return str(p.resolve())
        found = shutil.which(explicit)
        if found:
            return found
        raise RuntimeError(f"指定的 ldid 不可用: {explicit}")
    for cand in (
        shutil.which("ldid"),
        r"U:\anti\yz\tools\ldid.exe",
    ):
        if cand and Path(cand).is_file():
            return str(Path(cand).resolve())
    return None


def _read_pck_entries(pck_bytes: bytes) -> list[str]:
    """解析 Godot 4.x GDPC v2 头部文件列表，用于静态核验零外置资产/静态库泄漏。"""
    if len(pck_bytes) < 96 or pck_bytes[:4] != b"GDPC":
        return []
    pack_ver, _maj, _min, _patch, _flags, _file_base = struct.unpack_from("<IIIIIQ", pck_bytes, 4)
    # Godot 4.3 (pack_ver == 2): 4B magic + 5*4B(pack_ver/maj/min/patch/flags) + 8B file_base + 64B reserved = 96B
    pos = 4 + 20 + 8 + 64 if pack_ver >= 2 else 4 + 16 + 64
    if pos + 4 > len(pck_bytes):
        return []
    file_count = struct.unpack_from("<I", pck_bytes, pos)[0]
    pos += 4
    entries: list[str] = []
    for _ in range(file_count):
        if pos + 4 > len(pck_bytes):
            break
        path_len = struct.unpack_from("<I", pck_bytes, pos)[0]
        pos += 4
        if pos + path_len + 8 + 8 + 16 + (4 if pack_ver >= 2 else 0) > len(pck_bytes):
            break
        raw_path = pck_bytes[pos : pos + path_len].rstrip(b"\x00").decode("utf-8", errors="replace")
        entries.append(raw_path)
        pos += path_len + 8 + 8 + 16 + (4 if pack_ver >= 2 else 0)
    return entries


def cmd_export_pck(args: argparse.Namespace) -> None:
    godot = Path(args.godot).resolve()
    project_dir = Path(args.project).resolve()
    output = Path(args.output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)

    # 本地热打 .pck 时若存在临时 .a，确保不会被打进 .pck（云端 export_presets.cfg 不排除 *.a）
    ios_bin_dir = project_dir / "bin" / "ios"
    stashed: list[tuple[Path, Path]] = []
    tmp_stash_dir: Path | None = None
    try:
        if ios_bin_dir.is_dir():
            a_files = list(ios_bin_dir.glob("*.a"))
            if a_files:
                tmp_stash_dir = Path(tempfile.mkdtemp(prefix="celcia_stash_a_"))
                for af in a_files:
                    dst = tmp_stash_dir / af.name
                    shutil.move(str(af), str(dst))
                    stashed.append((dst, af))

        run_cmd([str(godot), "--headless", "--path", str(project_dir), "--export-pack", "iOS", str(output)])
    finally:
        for dst, orig in stashed:
            if dst.exists():
                shutil.move(str(dst), str(orig))
        if tmp_stash_dir and tmp_stash_dir.exists():
            shutil.rmtree(tmp_stash_dir, ignore_errors=True)

    size_mb = output.stat().st_size / (1024 * 1024)
    entries = _read_pck_entries(output.read_bytes())
    leaked = [
        e
        for e in entries
        if os.path.splitext(e.lower())[1] in FORBIDDEN_PCK_EXTS or os.path.basename(e).lower() in FORBIDDEN_NAMES
    ]
    if leaked:
        raise RuntimeError(f"[export-pck] PCK 内检测到禁止入壳文件: {leaked[:10]}")
    print(f"[export-pck] 导出完成: {output} ({size_mb:.2f} MiB, entries={len(entries)})")


def _add_dir_to_zip(zf: zipfile.ZipFile, src_dir: Path, arc_root: str, exec_name: str | None) -> None:
    for root, dirs, files in os.walk(src_dir):
        dirs[:] = sorted(d for d in dirs if d != "__MACOSX")
        files.sort()
        rel_root = Path(root).relative_to(src_dir)
        for fname in files:
            if fname in SKIP_ZIP_NAMES or fname.endswith(".import") or fname.endswith(".a"):
                continue
            fpath = Path(root) / fname
            arcname = str(Path(arc_root) / rel_root / fname).replace("\\", "/")
            info = zipfile.ZipInfo(arcname)
            info.compress_type = zipfile.ZIP_DEFLATED
            is_exec = exec_name is not None and fname == exec_name and str(rel_root) == "."
            mode = 0o100755 if is_exec else 0o100644
            info.external_attr = mode << 16
            with open(fpath, "rb") as f:
                zf.writestr(info, f.read())


def cmd_package(args: argparse.Namespace) -> None:
    shell_path = Path(args.app_shell).resolve()
    pck_path = Path(args.pck).resolve() if args.pck else None
    out_ipa = Path(args.output).resolve()
    out_ipa.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="celcia_ipa_") as tmp:
        tmp_dir = Path(tmp)
        app_dir: Path | None = None
        if shell_path.is_dir() and shell_path.suffix == ".app":
            app_dir = tmp_dir / shell_path.name
            shutil.copytree(shell_path, app_dir, symlinks=True)
        else:
            with zipfile.ZipFile(shell_path, "r") as zf:
                zf.extractall(tmp_dir)
            for candidate in tmp_dir.rglob("*.app"):
                if candidate.is_dir() and "__MACOSX" not in candidate.parts:
                    app_dir = candidate
                    break
        if app_dir is None:
            raise RuntimeError(f"未在母包中找到 .app 目录: {shell_path}")

        info_plist = app_dir / "Info.plist"
        with open(info_plist, "rb") as f:
            plist_data = plistlib.load(f)
        exec_name = str(plist_data.get("CFBundleExecutable", app_dir.stem))

        if pck_path is not None:
            if not pck_path.is_file():
                raise RuntimeError(f"PCK 文件不存在: {pck_path}")
            # 替换 .app 内全部 .pck（严格保持与 CFBundleExecutable 同名）
            existing_pcks = list(app_dir.glob("*.pck"))
            if existing_pcks:
                for ep in existing_pcks:
                    shutil.copy2(pck_path, ep)
            else:
                shutil.copy2(pck_path, app_dir / f"{exec_name}.pck")

            # 防坑 24：若传入母包为工作区目录且允许反写，或指定 --out-shell，则同步更新母包 PCK
            if shell_path.is_dir() and shell_path.suffix == ".app" and not args.no_sync_shell:
                shutil.copy2(pck_path, shell_path / f"{exec_name}.pck")

        # 若指定了 --entitlements，则使用 ldid 重新签入 TrollStore 三大权限
        if args.entitlements:
            ldid_bin = _resolve_ldid(args.ldid)
            if not ldid_bin:
                raise RuntimeError("指定了 --entitlements 但未找到 ldid 可执行文件")
            ent_path = Path(args.entitlements).resolve()
            if not ent_path.is_file():
                raise RuntimeError(f"Entitlements 文件不存在: {ent_path}")
            bin_path = app_dir / exec_name
            run_cmd([ldid_bin, f"-S{ent_path}", str(bin_path)])

        if args.out_shell:
            out_shell = Path(args.out_shell).resolve()
            out_shell.parent.mkdir(parents=True, exist_ok=True)
            with zipfile.ZipFile(out_shell, "w", compression=zipfile.ZIP_DEFLATED) as zf:
                _add_dir_to_zip(zf, app_dir, app_dir.name, exec_name)
            print(f"[package] 已输出母包: {out_shell} ({out_shell.stat().st_size / (1024 * 1024):.2f} MiB)")

        with zipfile.ZipFile(out_ipa, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            _add_dir_to_zip(zf, app_dir, f"Payload/{app_dir.name}", exec_name)
        print(f"[package] 已输出 IPA: {out_ipa} ({out_ipa.stat().st_size / (1024 * 1024):.2f} MiB)")


def _check_macho_pure_arm64(bin_bytes: bytes) -> tuple[bool, str]:
    if len(bin_bytes) < 16:
        return False, "too_small"
    magic = struct.unpack_from("<I", bin_bytes, 0)[0]
    # MH_MAGIC_64 = 0xfeedfacf, CPU_TYPE_ARM64 = 0x0100000c
    if magic == 0xFEEDFACF:
        cputype = struct.unpack_from("<I", bin_bytes, 4)[0]
        return (cputype == 0x0100000C), f"thin_64(cputype=0x{cputype:08x})"
    # FAT_MAGIC = 0xcafebabe (big-endian)
    magic_be = struct.unpack_from(">I", bin_bytes, 0)[0]
    if magic_be == 0xCAFEBABE:
        nfat = struct.unpack_from(">I", bin_bytes, 4)[0]
        cpus = [struct.unpack_from(">I", bin_bytes, 8 + i * 20)[0] for i in range(nfat)]
        is_pure = len(cpus) > 0 and all(c == 0x0100000C for c in cpus)
        return is_pure, f"fat(cpus={[hex(c) for c in cpus]})"
    return False, f"unknown_magic(0x{magic:08x})"


def cmd_verify_ipa(args: argparse.Namespace) -> None:
    ipa_path = Path(args.ipa).resolve()
    if not ipa_path.is_file():
        raise RuntimeError(f"IPA 不存在: {ipa_path}")

    ldid_bin = _resolve_ldid(args.ldid) if args.ldid else _resolve_ldid(None)
    errors: list[str] = []
    size_mb = round(ipa_path.stat().st_size / (1024 * 1024), 2)
    report: dict[str, object] = {
        "ipa": str(ipa_path),
        "size_mb": size_mb,
        "ldid_used": ldid_bin,
    }

    if size_mb >= MAX_IPA_SIZE_MB:
        errors.append(f"IPA 体积超限: {size_mb:.2f} MiB >= {MAX_IPA_SIZE_MB:.0f} MiB")

    with zipfile.ZipFile(ipa_path, "r") as zf:
        infos = zf.infolist()
        names = [i.filename for i in infos]
        app_prefixes = sorted(
            {
                n.split("/")[1]
                for n in names
                if n.startswith("Payload/") and len(n.split("/")) >= 3 and n.split("/")[1].endswith(".app")
            }
        )
        if len(app_prefixes) != 1:
            errors.append(f"Payload/*.app 数量异常: {app_prefixes}")
        app_name = app_prefixes[0] if app_prefixes else ""
        plist_member = f"Payload/{app_name}/Info.plist"
        if plist_member not in names:
            errors.append(f"缺少 {plist_member}")
            plist_data: dict[str, object] = {}
        else:
            plist_data = plistlib.loads(zf.read(plist_member))

        exec_name = str(plist_data.get("CFBundleExecutable", ""))
        exec_member = f"Payload/{app_name}/{exec_name}"
        orientations = list(plist_data.get("UISupportedInterfaceOrientations", []) or [])
        report["bundle_id"] = plist_data.get("CFBundleIdentifier")
        report["min_ios_version"] = plist_data.get("MinimumOSVersion")
        report["file_sharing"] = bool(plist_data.get("UIFileSharingEnabled"))
        report["open_in_place"] = bool(plist_data.get("LSSupportsOpeningDocumentsInPlace"))
        report["requires_full_screen"] = bool(plist_data.get("UIRequiresFullScreen"))
        report["orientations"] = orientations

        if not report["file_sharing"] or not report["open_in_place"]:
            errors.append("Info.plist 缺少 UIFileSharingEnabled 或 LSSupportsOpeningDocumentsInPlace")
        if not report["requires_full_screen"]:
            errors.append("Info.plist 缺少 UIRequiresFullScreen=true")
        if (
            "UIInterfaceOrientationLandscapeLeft" not in orientations
            or "UIInterfaceOrientationLandscapeRight" not in orientations
        ):
            errors.append(f"Info.plist 缺少双向横屏配置: {orientations}")

        # 校验主可执行文件权限 0755、纯 arm64 Mach-O 与嵌入 Entitlements
        exec_info = next((i for i in infos if i.filename == exec_member), None)
        if exec_info is None:
            errors.append(f"缺少主可执行文件: {exec_member}")
        else:
            perm = (exec_info.external_attr >> 16) & 0o777
            report["exec_perm"] = oct(perm)
            if (perm & 0o111) == 0:
                errors.append(f"主可执行文件缺少执行权限: {oct(perm)}")
            bin_bytes = zf.read(exec_member)
            is_arm64, macho_desc = _check_macho_pure_arm64(bin_bytes)
            report["macho_arm64"] = is_arm64
            report["macho_desc"] = macho_desc
            if not is_arm64:
                errors.append(f"主可执行文件不是纯 arm64 Mach-O: {macho_desc}")

            if ldid_bin:
                with tempfile.TemporaryDirectory(prefix="celcia_ldid_") as tmp:
                    tmp_bin = Path(tmp) / exec_name
                    tmp_bin.write_bytes(bin_bytes)
                    proc = subprocess.run(
                        [ldid_bin, "-e", str(tmp_bin)],
                        capture_output=True,
                        text=True,
                        encoding="utf-8",
                        errors="replace",
                    )
                    ent_text = proc.stdout
                    missing_ent = [k for k in REQUIRED_ENTITLEMENTS if k not in ent_text]
                    report["ldid_e_rc"] = proc.returncode
                    report["missing_entitlements"] = missing_ent
                    if proc.returncode != 0 or missing_ent:
                        errors.append(f"ldid -e 校验 TrollStore Entitlements 失败 (rc={proc.returncode}): {missing_ent}")
            else:
                missing_ent = [k for k in REQUIRED_ENTITLEMENTS if k.encode("utf-8") not in bin_bytes]
                report["missing_entitlements"] = missing_ent
                if missing_ent:
                    errors.append(f"主二进制缺少 TrollStore Entitlements: {missing_ent}")

        # 校验 .pck 存在、与可执行文件同名、含开源中文字体且零原版资产泄漏
        pck_members = [n for n in names if n.startswith(f"Payload/{app_name}/") and n.endswith(".pck")]
        report["pck_files"] = pck_members
        expected_pck = f"Payload/{app_name}/{exec_name}.pck"
        if expected_pck not in pck_members:
            errors.append(f"IPA 内缺少主数据包 {expected_pck}（当前: {pck_members}）")

        leaked_ipa: list[str] = []
        for n in names:
            if "__MACOSX" in n.split("/"):
                leaked_ipa.append(n)
                continue
            base = os.path.basename(n).lower()
            ext = os.path.splitext(base)[1]
            if base in FORBIDDEN_NAMES or ext in FORBIDDEN_IPA_EXTS:
                leaked_ipa.append(n)
        report["leaked_files"] = leaked_ipa
        if leaked_ipa:
            errors.append(f"IPA 内检测到禁止入壳文件: {leaked_ipa[:10]}")

        leaked_pck: list[str] = []
        pck_entry_count = 0
        has_embedded_font = False
        if expected_pck in pck_members:
            pck_entries = _read_pck_entries(zf.read(expected_pck))
            pck_entry_count = len(pck_entries)
            for e in pck_entries:
                low = e.lower()
                if "notosanssc-regular.otf" in low:
                    has_embedded_font = True
                base = os.path.basename(low)
                ext = os.path.splitext(base)[1]
                if base in FORBIDDEN_NAMES or ext in FORBIDDEN_PCK_EXTS:
                    leaked_pck.append(e)
        report["pck_entry_count"] = pck_entry_count
        report["pck_has_embedded_font"] = has_embedded_font
        report["leaked_pck_files"] = leaked_pck
        if leaked_pck:
            errors.append(f"PCK 内检测到禁止入壳文件: {leaked_pck[:10]}")
        if pck_entry_count == 0:
            errors.append("PCK 头部条目解析为空，疑似损坏或格式异常")
        elif not has_embedded_font:
            errors.append("PCK 内未检测到内嵌开源中文字体 NotoSansSC-Regular.otf")

    report["passed"] = len(errors) == 0
    report["errors"] = errors

    if args.report:
        rp = Path(args.report).resolve()
        rp.parent.mkdir(parents=True, exist_ok=True)
        rp.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")

    print(json.dumps(report, ensure_ascii=False, indent=2))
    if errors:
        sys.exit(1)


def main() -> None:
    parser = argparse.ArgumentParser(description="《圣骑士塞尔西娅》TrollStore IPA 打包与硬检工具")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_exp = sub.add_parser("export-pck", help="使用 Godot 4.3 导出纯净 iOS .pck")
    p_exp.add_argument("--godot", required=True)
    p_exp.add_argument("--project", default="project")
    p_exp.add_argument("--output", required=True)
    p_exp.set_defaults(func=cmd_export_pck)

    p_pkg = sub.add_parser("package", help="基于云端母包组装 TrollStore .ipa")
    p_pkg.add_argument("--app-shell", required=True)
    p_pkg.add_argument("--pck", default=None)
    p_pkg.add_argument("--out-shell", default=None)
    p_pkg.add_argument("--entitlements", default=None)
    p_pkg.add_argument("--ldid", default=None)
    p_pkg.add_argument("--no-sync-shell", action="store_true")
    p_pkg.add_argument("--output", required=True)
    p_pkg.set_defaults(func=cmd_package)

    p_ver = sub.add_parser("verify-ipa", help="硬检 IPA 结构、纯 arm64、三权限与零外置资产泄漏")
    p_ver.add_argument("--ipa", required=True)
    p_ver.add_argument("--ldid", default=None)
    p_ver.add_argument("--report", default="reports/ipa_report.json")
    p_ver.set_defaults(func=cmd_verify_ipa)

    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
