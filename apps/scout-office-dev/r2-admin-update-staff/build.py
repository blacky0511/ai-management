"""Build, fixture-test and package a SHA-pinned update. Run as an ordinary user."""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading
import secrets
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
STAGING = ROOT / "reports" / "작전실-검토-20261124" / "work" / "FOLD-UI-20261124-01" / "mobile-direct-71843859" / "install-staging-81274308"
PRODUCT = "password-product"
RELEASE = "release-8E5AE1A0"
MANIFEST = PRODUCT + ".sha256.json"
PREVIOUS = "B19359E600B2D5B1AE3EABB68F2434EF9430F4BDE1341D63E8213D5F6F5D9376"
PLATFORM = "503EA418D9648CB873E8C4199A03218EDDFE4C1B28D918C7BEA59631192ECB12"
INSTALLED = HERE.parent / "r2-login-update"
CANDIDATE = HERE.parent / "r2-staff-update"


def check(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(content):
    return hashlib.sha256(content).hexdigest().upper()


def plain(path):
    for part in (path, *path.parents):
        check(not (part.lstat().st_file_attributes & 0x400), f"Reparse path: {part}")


def safe_read(path):
    plain(path)
    return path.read_bytes()


def build(args):
    check(not ctypes.windll.shell32.IsUserAnAdmin(), "Use an ordinary non-elevated process to build and test")
    candidate = Path(args.candidate).absolute()
    bundle = json.loads(safe_read(candidate / "update.json"))
    plat_file = STAGING / "payload.sha256.json"
    old_file = INSTALLED / MANIFEST
    new_file = candidate / MANIFEST
    platform = safe_read(plat_file)
    old, new = safe_read(old_file), safe_read(new_file)
    check(digest(platform) == PLATFORM and digest(old) == PREVIOUS, "Historical package did not match the installation pin")
    check(digest(new) == args.sha256 == bundle["newManifestSha256"] and bundle["baseManifestSha256"] == PREVIOUS, "Independent candidate pin mismatch")
    before, after = json.loads(old), json.loads(new)
    check(before.keys() <= after.keys(), "Release may only add approved product files")
    changed = {k for k in after if before.get(k) != after[k]}
    check(all(k == "r2_forest.py" or k.startswith("forest/") for k in changed), "Only approved forest files may be updated")
    expected = {PRODUCT + "/" + k: {"old":before.get(k), "new":after[k]} for k in changed}
    expected[MANIFEST] = {"old": PREVIOUS, "new": args.sha256}
    check(bundle["files"] == {**expected, MANIFEST: {"old": PREVIOUS, "new": args.sha256}}, "Declared installation changes do not match manifests")
    csc = Path(os.environ["SystemRoot"]) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
    with tempfile.TemporaryDirectory(prefix="scout-release-check-") as scratch:
        temp = Path(scratch)
        for name, data in (("platform", platform), ("old", old), ("new", new)):
            (temp / name).write_bytes(data)
        with zipfile.ZipFile(temp / "delta", "w") as archive:
            for key in sorted(changed):
                data = safe_read(candidate / PRODUCT / key)
                check(digest(data) == after[key], f"Candidate bytes mismatch: {key}")
                archive.writestr(zipfile.ZipInfo(key), data, compress_type=zipfile.ZIP_DEFLATED)
        flags = [str(csc), "/nologo", "/platform:x64", "/optimize+", "/r:System.IO.Compression.dll",
                 "/r:System.Web.Extensions.dll", *(f"/resource:{temp/name},{name}" for name in ("platform", "old", "new", "delta"))]
        for name, main, sources in (("Fixture", "Fixture", ["Fixture.cs"]), ("ScoutForestUpdate", "Program", [])):
            subprocess.run([*flags, "/main:ScoutUpdate." + main, f"/out:{temp/(name+'.exe')}", "Release.cs", "Windows.cs", "Bridge.cs", *sources], cwd=HERE, check=True)
        app = temp / "mock-installation"
        shutil.copytree(STAGING / "payload", app)
        previous_product = app / RELEASE / PRODUCT
        sys.path.insert(0,str(HERE.parent))
        from build_r2_forest import previous_files, sha
        baseline_root = HERE.parent / "r2-office-update" / PRODUCT
        baseline = previous_files()
        current = {}
        login_delta = HERE.parent / "r2-login-update" / PRODUCT
        for key, digest_value in json.loads(old).items():
            overlay = login_delta / key
            base_path = baseline_root / key
            data = overlay.read_bytes() if overlay.is_file() else (base_path.read_bytes() if base_path.is_file() else baseline.get(key))
            check(data is not None, "Missing B193 fixture file: " + key)
            check(sha(data) == digest_value, "B193 fixture file mismatch: " + key)
            current[key] = data
        for key, data in current.items():
            dest=previous_product/key
            dest.parent.mkdir(parents=True,exist_ok=True)
            dest.write_bytes(data)
        (app / RELEASE / MANIFEST).write_bytes(old)
        for previous in ("FF03A84310EF1A5C",PREVIOUS[:16]):
            prior_work=app/("forest-update-"+previous)
            prior_work.mkdir()
            (prior_work/"completed-fixture").write_bytes(b"x")
        test = str(temp / "Fixture.exe")
        subprocess.run([test, str(app)], check=True)
        sys.path.insert(0,str(HERE.parent))
        import forest_bridge
        from village_reader import VillageServer
        fixture_key=temp/"probe.key"
        fixture_key.write_bytes(secrets.token_urlsafe(32).encode())
        forest_bridge.KEY_FILE=fixture_key
        with VillageServer({},board_origin=True) as origin:
            listener=threading.Thread(target=origin.serve_forever,daemon=True)
            listener.start()
            try:
                subprocess.run([test,"bridge-probe",str(origin.server_port),str(fixture_key)],check=True)
            finally:
                origin.shutdown()
                listener.join()
        linked, outside = app / RELEASE / PRODUCT / "fixture-link", temp / "separate-empty-directory"
        outside.mkdir()
        subprocess.run([str(Path(os.environ["SystemRoot"]) / "System32" / "cmd.exe"), "/d", "/c", "mklink", "/J", str(linked), str(outside)], check=True, stdout=subprocess.DEVNULL)
        try:
            subprocess.run([test, "link", str(app)], check=True)
        finally:
            linked.rmdir()
        if args.local_health:
            subprocess.run([test, "health"], check=True)
            subprocess.run([test, "origin-task"],check=True)
        if not args.check_only:
            output = HERE / ("forest-" + args.sha256[:12])
            output.mkdir(exist_ok=False)
            exe = output / "ScoutForestUpdate.exe"
            shutil.copyfile(temp / exe.name, exe)
            pin = digest(exe.read_bytes())
            template = (HERE / "Operator.txt").read_text(encoding="utf-8")
            (output / "관리자-실행안내.txt").write_text(template.replace("@SHA@", pin).replace("@SOURCE@", str(exe)).replace("@NEW@", args.sha256), encoding="utf-8-sig")
            print(f"Executable SHA256 {pin}\nProduct SHA256 {args.sha256}\nChanged product files {len(changed)}\n{exe}")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--sha256", required=True, help="Exact candidate manifest SHA256 from the separately reviewed release")
    p.add_argument("--candidate", type=Path, default=CANDIDATE)
    p.add_argument("--check-only", action="store_true")
    p.add_argument("--local-health", action="store_true")
    build(p.parse_args())
