"""조사병단 문장(crest.svg)을 만든다: 방패 테두리 + 겹친 두 날개(뒤 파랑, 앞 흰색).

    python v2/ops/build-crest.py            # v2/assets/crest.svg 를 다시 쓴다

깃발·표지판·머리줄에서 모두 이 파일 하나를 쓴다. 날개 모양을 고치려면 아래 숫자만 바꾸면 된다.
"""
import math
import pathlib

OUT = pathlib.Path(__file__).resolve().parent.parent / "assets" / "crest.svg"

# 깃털 줄: (첫 깃털 뿌리 x, y, 깃털 수). 왼쪽 줄이 가장 낮고 짧으며 오른쪽으로 갈수록 높아진다.
COLUMNS = [(41.0, 90.0, 6), (53.5, 85.0, 8), (66.0, 79.5, 9)]
STEP = 7.3  # 깃털 사이 세로 간격
LEAN = 2.1  # 위로 갈수록 오른쪽으로 기우는 정도
ANGLE = -31.0  # 깃털이 향하는 방향(도). 음수 = 오른쪽 위
LENGTH = 18.5
WIDTH = 4.3


def feather(x, y, length, width, angle):
    """뿌리 (x, y) 에서 angle 방향으로 뻗는 잎 모양 깃털."""
    a = math.radians(angle)
    ca, sa = math.cos(a), math.sin(a)

    def pt(u, v):
        return f"{x + u * ca - v * sa:.1f} {y + u * sa + v * ca:.1f}"

    return (
        f"M{pt(0, 0)}"
        f"C{pt(length * 0.18, -width)} {pt(length * 0.78, -width)} {pt(length, -width * 0.15)}"
        f"C{pt(length * 0.86, width * 0.95)} {pt(length * 0.3, width * 1.05)} {pt(0, 0)}Z"
    )


def wing():
    parts = []
    for x0, y0, count in COLUMNS:
        for i in range(count):
            grow = 1.0 + 0.012 * i
            parts.append(feather(x0 + LEAN * i, y0 - STEP * i, LENGTH * grow, WIDTH, ANGLE))
    return "".join(parts)


def main():
    feathers = wing()
    quill = "M27 104.5L45.5 88.5L50 93.5Z"  # 날개 밑동(깃촉)
    svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120" role="img" aria-label="조사병단 문장">
  <path d="M21 15H99V77L60 110L21 77Z" fill="#101a16" fill-opacity="0.38" stroke="#1b241f" stroke-width="7.5" stroke-linejoin="round"/>
  <path d="M21 15H99V77L60 110L21 77Z" fill="none" stroke="#f1ecdc" stroke-width="3.2" stroke-linejoin="round"/>
  <path d="M60 15V62M21 33H99" fill="none" stroke="#f1ecdc" stroke-width="2.4" stroke-opacity="0.9"/>
  <g transform="translate(113 3) scale(-0.94 0.94)" fill="#2f4d8f" stroke="#7f9ad0" stroke-width="0.9" stroke-linejoin="round">
    <path d="{quill}" fill="#1c2f5c" stroke="#101a30"/>
    <path d="{feathers}"/>
  </g>
  <g fill="#f7f4ea" stroke="#262c29" stroke-width="1.05" stroke-linejoin="round">
    <path d="{quill}"/>
    <path d="{feathers}"/>
  </g>
</svg>
"""
    OUT.write_text(svg, encoding="utf-8", newline="\n")
    print(f"wrote {OUT} ({len(svg)} bytes)")


if __name__ == "__main__":
    main()
