"""병단 마을 캐릭터·거인 아틀라스 빌더 (디자인 자산 전용 도구).

사용법:
  # 8자세 시트(4칸 x 2줄) 등록: 윗줄 서기·걷기A·걷기B·손들기 / 아랫줄 졸기·만세·비행·베기
  python ops/build-cast-atlas.py add <employee_id> <sheet.png> idle,walkA,walkB,raise,sleep,cheer,fly,slash 2

  # 2자세 시트(왼쪽 평상복 서기, 오른쪽 입체기동 비행) 등록 — 자세 목록을 생략하면 이 구성으로 본다
  python ops/build-cast-atlas.py add <employee_id> <sheet.png>

  python ops/build-cast-atlas.py build                       # 캐릭터 아틀라스만 다시 만들기
  python ops/build-cast-atlas.py titan <name> <titan.png>    # 거인 1마리(투명 배경 전신) 등록

하는 일:
  1) 시트에서 캐릭터 덩어리를 찾아 줄(위→아래)·칸(왼→오) 순서로 자른다. 잡티·구분선·테두리는 버린다.
     투명 배경이 아니면 모서리 색(단색 초록 등)을 배경으로 보고 지운다.
  2) assets/sprites/cast/<id>-<자세>.png 로 저장한다.
  3) cast 폴더 전체로 assets/sprites/cast.webp 를 만든다. 가로 = 자세(POSES 순서), 세로 = 캐릭터.
  4) assets/app.js 의 ST_CAST(줄 순서)·ST_CAST_POSES(캐릭터별 가진 자세)를 갱신한다.

칸 규격: 320x240, 그림은 칸의 아래-가운데에 맞춘다. 서 있는 모습(idle)의 키를 224px 로 맞추고
같은 시트의 다른 자세에도 같은 배율을 쓴다(칸을 넘으면 그 자세만 줄인다).
"""
import io
import json
import os
import re
import sys

import numpy as np
from PIL import Image
from scipy import ndimage

# 아틀라스 가로 칸 순서. app.js 의 ST_POSES 와 반드시 같아야 한다.
POSES = ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"]
CELL_W, CELL_H = 320, 240
IDLE_H = 224
V2_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CAST_DIR = os.path.join(V2_DIR, "assets", "sprites", "cast")
ATLAS_PATH = os.path.join(V2_DIR, "assets", "sprites", "cast.webp")
APP_JS = os.path.join(V2_DIR, "assets", "app.js")
MARK = re.compile(r"(// CAST-ATLAS:BEGIN[^\n]*\n)(.*?)(\n\s*// CAST-ATLAS:END)", re.S)
# 거인: 칸 320x480(2:3), 가로로 N칸 한 줄. 전신을 칸 아래-가운데에 맞춘다.
TITAN_W, TITAN_H = 320, 480
TITAN_DIR = os.path.join(V2_DIR, "assets", "sprites", "titans")
TITAN_ATLAS_PATH = os.path.join(V2_DIR, "assets", "sprites", "titans.webp")
TITAN_MARK = re.compile(r"(// TITAN-ATLAS:BEGIN[^\n]*\n)(.*?)(\n\s*// TITAN-ATLAS:END)", re.S)


def solid_mask(img: Image.Image):
    """(RGBA 배열, 그림이 있는 자리) 를 돌려준다. 투명 배경이 없으면 모서리 색을 배경으로 지운다."""
    arr = np.array(img.convert("RGBA"))
    alpha = arr[..., 3]
    if (alpha < 128).mean() > 0.02:
        return arr, alpha >= 128
    rgb = arr[..., :3].astype(np.int32)
    h, w = alpha.shape
    corners = np.concatenate([rgb[:8, :8].reshape(-1, 3), rgb[:8, -8:].reshape(-1, 3), rgb[-8:, :8].reshape(-1, 3), rgb[-8:, -8:].reshape(-1, 3)])
    bg = np.median(corners, axis=0)
    return arr, np.abs(rgb - bg).max(axis=2) > 60


def cut_sheet(img: Image.Image, count: int, rows: int = 1):
    """시트에서 큰 덩어리 count 개를 찾아 줄·칸 순서대로 잘라 낸 RGBA 그림 목록을 돌려준다."""
    arr, solid = solid_mask(img)
    h, w = solid.shape
    inset = max(4, w // 200)  # 테두리 선 제거
    solid[:inset, :] = solid[-inset:, :] = False
    solid[:, :inset] = solid[:, -inset:] = False
    # 칸 구분선 같은 가는 선은 버린다: 굵은 부분(몸)과 이어진 그림만 남긴다.
    core = ndimage.binary_opening(solid, iterations=2)
    solid = ndimage.binary_propagation(core, mask=solid)
    # 손에 든 칼·소품처럼 몸에서 살짝 떨어진 조각을 몸과 한 덩어리로 묶는다.
    grown = ndimage.binary_dilation(solid, iterations=max(6, w // 150))
    labels, n = ndimage.label(grown)
    comps = []
    for i, sl in enumerate(ndimage.find_objects(labels), 1):
        mine = (labels[sl] == i) & solid[sl]
        area = int(mine.sum())
        if area < w * h * 0.003:
            continue  # 구분선·잡티
        comps.append({"id": i, "area": area, "sl": sl, "cx": (sl[1].start + sl[1].stop) / 2, "cy": (sl[0].start + sl[0].stop) / 2})
    comps.sort(key=lambda c: -c["area"])
    comps = comps[:count]
    if len(comps) != count:
        raise SystemExit(f"그림 덩어리를 {len(comps)}개만 찾았습니다(기대 {count}개). 자세끼리 붙었거나 빠진 칸이 있는지 확인하세요.")
    comps.sort(key=lambda c: c["cy"])
    per_row = count // rows if rows > 0 else count
    ordered = []
    for r in range(rows):
        chunk = comps[r * per_row : (r + 1) * per_row] if r < rows - 1 else comps[r * per_row :]
        ordered.extend(sorted(chunk, key=lambda c: c["cx"]))
    pieces = []
    for c in ordered:
        sl = c["sl"]
        mine = (labels[sl] == c["id"]) & solid[sl]
        piece = arr[sl].copy()
        piece[~mine] = 0
        piece[mine, 3] = 255
        ys, xs = np.where(mine)
        pieces.append(Image.fromarray(piece).crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)))
    return pieces


def drop_specks(piece: Image.Image) -> Image.Image:
    """몸에서 떨어져 있는 작은 조각(조는 그림의 zz 글자 등)을 지우고 다시 딱 맞게 자른다."""
    arr = np.array(piece)
    solid = arr[..., 3] >= 128
    labels, n = ndimage.label(solid, structure=np.ones((3, 3)))
    if n <= 1:
        return piece
    areas = ndimage.sum(solid, labels, index=range(1, n + 1))
    keep = np.isin(labels, [i + 1 for i, area in enumerate(areas) if area >= areas.max() * 0.05])
    arr[~keep] = 0
    ys, xs = np.where(keep)
    return Image.fromarray(arr).crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))


def add(emp_id: str, sheet_path: str, poses, rows: int) -> None:
    unknown = [p for p in poses if p not in POSES]
    if unknown:
        raise SystemExit(f"모르는 자세 이름: {unknown} (쓸 수 있는 이름: {POSES})")
    os.makedirs(CAST_DIR, exist_ok=True)
    pieces = cut_sheet(Image.open(sheet_path), len(poses), rows)
    meta_path = os.path.join(CAST_DIR, f"{emp_id}.json")
    if "idle" in poses:
        scale = IDLE_H / pieces[poses.index("idle")].height
    elif os.path.exists(meta_path):
        with open(meta_path, encoding="utf-8") as fh:
            scale = json.load(fh)["scale"]  # 앞서 등록한 시트와 같은 크기로 그렸다고 본다
    else:
        raise SystemExit("처음 등록하는 캐릭터의 시트에는 서 있는 모습(idle)이 있어야 크기를 맞출 수 있습니다.")
    with open(meta_path, "w", encoding="utf-8") as fh:
        json.dump({"scale": scale}, fh)
    for pose, piece in zip(poses, pieces):
        if pose == "sleep":
            piece = drop_specks(piece)  # 그림에 같이 그려진 "zz" 글자는 뺀다 (화면에서 Zz 표시를 따로 띄운다)
        k = min(scale, CELL_W / piece.width, CELL_H / piece.height)
        out = piece.resize((max(1, round(piece.width * k)), max(1, round(piece.height * k))), Image.LANCZOS)
        out.save(os.path.join(CAST_DIR, f"{emp_id}-{pose}.png"))
        print(f"  {emp_id}-{pose}: {out.size}")


def build() -> None:
    ids = sorted(n[: -len("-idle.png")] for n in os.listdir(CAST_DIR) if n.endswith("-idle.png"))
    if not ids:
        raise SystemExit("cast 폴더에 등록된 캐릭터가 없습니다.")
    atlas = Image.new("RGBA", (CELL_W * len(POSES), CELL_H * len(ids)), (0, 0, 0, 0))
    have = {}
    for row, emp_id in enumerate(ids):
        have[emp_id] = []
        for col, pose in enumerate(POSES):
            path = os.path.join(CAST_DIR, f"{emp_id}-{pose}.png")
            if not os.path.exists(path):
                continue
            img = Image.open(path).convert("RGBA")
            atlas.alpha_composite(img, (col * CELL_W + (CELL_W - img.width) // 2, row * CELL_H + (CELL_H - img.height)))
            have[emp_id].append(pose)
    atlas.save(ATLAS_PATH, "WEBP", lossless=True, method=6)
    with io.open(APP_JS, encoding="utf-8") as fh:
        src = fh.read()
    if not MARK.search(src):
        raise SystemExit("app.js 에 CAST-ATLAS 표식이 없습니다.")
    block = (
        "  const ST_CAST = [" + ", ".join(f'"{i}"' for i in ids) + "];\n"
        "  const ST_CAST_POSES = {\n"
        + "".join(f'    "{i}": [' + ", ".join(f'"{p}"' for p in have[i]) + "],\n" for i in ids)
        + "  };"
    )
    src = MARK.sub(lambda m: m.group(1) + block + m.group(3), src)
    with io.open(APP_JS, "w", encoding="utf-8", newline="") as fh:
        fh.write(src)
    print(f"atlas {atlas.size} rows={len(ids)} -> {ATLAS_PATH} ({os.path.getsize(ATLAS_PATH)} bytes)")
    for emp_id in ids:
        print(f"  {emp_id}: {', '.join(have[emp_id])}")


def add_titan(name: str, image_path: str) -> None:
    """거인 1마리(투명 배경 전신 그림)를 등록한다. 가장자리의 반투명 테두리 잡티는 버린다."""
    os.makedirs(TITAN_DIR, exist_ok=True)
    body = cut_sheet(Image.open(image_path), 1)[0]
    scale = min(TITAN_W / body.width, (TITAN_H - 4) / body.height)
    body = body.resize((max(1, round(body.width * scale)), max(1, round(body.height * scale))), Image.LANCZOS)
    body.save(os.path.join(TITAN_DIR, f"{name}.png"))
    print(f"added titan {name}: {body.size}")


def build_titans() -> None:
    names = sorted(n[:-4] for n in os.listdir(TITAN_DIR) if n.endswith(".png"))
    if not names:
        raise SystemExit("titans 폴더에 등록된 거인이 없습니다.")
    atlas = Image.new("RGBA", (TITAN_W * len(names), TITAN_H), (0, 0, 0, 0))
    for col, name in enumerate(names):
        img = Image.open(os.path.join(TITAN_DIR, f"{name}.png")).convert("RGBA")
        atlas.alpha_composite(img, (col * TITAN_W + (TITAN_W - img.width) // 2, TITAN_H - img.height))
    atlas.save(TITAN_ATLAS_PATH, "WEBP", quality=92, method=6)
    with io.open(APP_JS, encoding="utf-8") as fh:
        src = fh.read()
    if not TITAN_MARK.search(src):
        raise SystemExit("app.js 에 TITAN-ATLAS 표식이 없습니다.")
    src = TITAN_MARK.sub(lambda m: m.group(1) + f"  const ST_TITAN_COUNT = {len(names)};" + m.group(3), src)
    with io.open(APP_JS, "w", encoding="utf-8", newline="") as fh:
        fh.write(src)
    print(f"titan atlas {atlas.size} count={len(names)} -> {TITAN_ATLAS_PATH} ({os.path.getsize(TITAN_ATLAS_PATH)} bytes)")


if __name__ == "__main__":
    args = sys.argv[1:]
    if len(args) >= 3 and args[0] == "add":
        add(args[1], args[2], (args[3] if len(args) > 3 else "idle,fly").split(","), int(args[4]) if len(args) > 4 else 1)
        build()
    elif args[:1] == ["build"]:
        build()
    elif len(args) >= 3 and args[0] == "titan":
        add_titan(args[1], args[2])
        build_titans()
    else:
        raise SystemExit(__doc__)
