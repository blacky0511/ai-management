"""Package the private city design as a relocatable, offline static site."""

import hashlib
import re
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo


WORK = Path(__file__).resolve().parent
RELEASES = WORK.parent / "design-release"


def fingerprint(data):
    return hashlib.sha256(data).hexdigest()[:12]


def package_forest(files):
    directory = WORK.parent / "design-preview" / "forest-command"
    html = (directory / "index.html").read_text(encoding="utf-8")
    shared = [WORK / "crews.js", WORK / "internal-case.js"]
    for script in shared:
        html = html.replace(f'<script src="../../work/{script.name}" defer></script>', "")
    html = html.replace('<script src="field-office.js" defer></script>', "")
    html = html.replace("../../work/index.html", "index.html")
    art = (directory / "camp-rpg.png").read_bytes()
    art_name = f"forest-{fingerprint(art)}.png"
    files[art_name] = art
    html = html.replace('"camp-rpg.png"', f'"{art_name}"')
    css = (directory / "forest.css").read_bytes()
    css = css.replace(b"../../work/assets/", b"assets/").replace(b"camp-rpg.png", art_name.encode())
    for original, data in (
        ("forest.js", b"\n;\n".join(path.read_bytes() for path in [*shared, directory / "field-office.js", directory / "forest.js"])),
        ("forest.css", css),
        ("approved-command.png", (directory / "approved-command.png").read_bytes()),
    ):
        name = f"forest-{fingerprint(data)}{Path(original).suffix}"
        files[name] = data
        html = html.replace(f'"{original}"', f'"{name}"')
    avatar_sources = {
        'erwin':'erwin','team-3':'levi','hange':'levi','levi':'levi','jean':'jean','mikasa':'annie','eren':'eren',
        'petra':'petra','oluo':'oluo','connie':'connie','eld':'eld','historia':'historia',
        'miche':'miche','sasha':'sasha','moblit':'moblit','armin':'erwin','bertolt':'bertolt','reiner':'reiner','ymir':'ymir','annie':'annie'
    }
    for avatar, source in avatar_sources.items():
        files[f'avatars/{avatar}.png'] = (WORK / 'assets' / 'residents' / f'{source}.png').read_bytes()
    files["forest.html"] = html.encode("utf-8")


def build_files():
    html = (WORK / "index.html").read_text(encoding="utf-8")
    css = (WORK / "style.css").read_bytes()
    tags = list(re.finditer(r'<script src="([^"/]+\.js)" defer></script>', html))
    if not tags:
        raise ValueError("No deferred city scripts found")
    js = b"\n;\n".join((WORK / tag[1]).read_bytes() for tag in tags)
    css_name = f"city-{fingerprint(css)}.css"
    js_name = f"city-{fingerprint(js)}.js"
    html = html.replace(tags[0][0], f'<script src="{js_name}" defer></script>')
    for tag in tags[1:]:
        html = html.replace(tag[0], "", 1)
    if 'href="style.css"' not in html:
        raise ValueError("City stylesheet is missing from the entry page")
    html = html.replace('href="style.css"', f'href="{css_name}"')
    html = html.replace("../design-preview/forest-command/index.html", "forest.html")
    files = {"index.html": html.encode("utf-8"), css_name: css, js_name: js}

    source = js.decode("utf-8")
    paths = set(re.findall(r"""["'](assets/[^"']+?\.(?:webp|png|svg|woff2))["']""",
                           html + "\n" + css.decode("utf-8") + "\n" + source))
    for image in re.findall(r"""\bimage:\s*["']([\w-]+)["']""", source):
        paths.add(f"assets/{image}.webp")
    for sprite in re.findall(r"""\bsprite:\s*["']([^"']+\.png)["']""", source):
        paths.add(f"assets/{sprite}")
    # Only the cast on the current muster roll ships with the village.
    cast = re.search(r"const portraitIds = '([a-z ]+)'", source)[1].split()
    for member in cast:
        sprite = WORK / "assets" / "residents" / f"{member}.png"
        if sprite.is_file():
            paths.add(sprite.relative_to(WORK).as_posix())
    for strip in re.findall(r"""\bworkStrip:\s*["']([^"']+\.png)["']""", source):
        paths.add(f"assets/{strip}")
    for street in re.findall(r"""\bkey:\s*'([\w-]+)',\s*name:\s*'[^']+',\s*shops:""", source):
        paths.add(f"assets/streets/scout-{street}.webp")
    rooms = (WORK / "assets" / "workrooms").glob("*.webp")
    paths.update(path.relative_to(WORK).as_posix() for path in rooms)
    for path in (WORK / "licenses").glob("*.txt"):
        paths.add(path.relative_to(WORK).as_posix())
    for name in paths:
        path = (WORK / name).resolve()
        if not path.is_relative_to(WORK):
            raise ValueError(f"Resource outside the design: {name}")
        files[name] = path.read_bytes()
    package_forest(files)
    return files


def main():
    files = build_files()
    digest = hashlib.sha256()
    for name, data in sorted(files.items()):
        digest.update(name.encode("utf-8") + b"\0" + hashlib.sha256(data).digest())
    release = "city-hq-" + digest.hexdigest()[:12]
    RELEASES.mkdir(exist_ok=True)
    folder = RELEASES / release
    archive = RELEASES / (release + ".zip")
    with TemporaryDirectory(dir=RELEASES) as temp:
        stage = Path(temp) / release
        stage.mkdir()
        packed = Path(temp) / archive.name
        with ZipFile(packed, "w") as bundle:
            for name, data in sorted(files.items()):
                target = stage / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(data)
                member = ZipInfo(name, (1980, 1, 1, 0, 0, 0))
                member.create_system = 3
                member.external_attr = 0o100644 << 16
                bundle.writestr(member, data, compress_type=ZIP_DEFLATED, compresslevel=9)
        if not folder.exists():
            stage.rename(folder)
        if not archive.exists():
            packed.rename(archive)
        with ZipFile(archive) as bundle:
            if set(bundle.namelist()) != set(files):
                raise ValueError("Archive inventory differs from the build")
            for name, data in files.items():
                if bundle.read(name) != data or (folder / name).read_bytes() != data:
                    raise ValueError(f"Release mismatch: {name}")
    print(folder / "index.html")
    print(archive)
    print(f"{len(files)} files, {archive.stat().st_size} bytes, SHA-256 {hashlib.sha256(archive.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()
