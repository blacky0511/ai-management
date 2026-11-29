"""Check the approved illustration itself against the packaged desktop reader."""
import sys
import threading
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

HANDOFF = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HANDOFF.parent / "apps" / "scout-office-dev"))
from village_reader import VillageServer, open_window, packaged_files


# Independent face landmarks on the final 1717 × 916 panorama.
CAST = [
    ("리바이", 811, 475, "찻잔"), ("엘빈", 879, 456, "합류"), ("한지", 940, 473, "수첩"),
    ("페트라", 1132, 637, "수선"), ("모블릿", 569, 296, "적는다"), ("미케", 510, 723, "기척"),
    ("오르오", 1257, 634, "망토"), ("엘드", 647, 737, "장비"), ("베르톨트", 989, 683, "점검표"),
    ("라이너", 655, 549, "시간"), ("히스토리아", 1288, 490, "갈기"), ("유미르", 1398, 480, "건초"),
    ("에렌", 1047, 196, "방향"), ("미카사", 558, 606, "간격"), ("아르민", 501, 301, "자료"),
    ("애니", 462, 608, "발놀림"), ("장", 1227, 209, "기동"), ("사샤", 359, 502, "감자"),
    ("코니", 470, 501, "식사"),
]

AFFILIATIONS = ["본부", "본부", "연구동", "해비실", "네이버웹사이트", "쿠팡트래픽",
                "국비실", "플레이스", "미배정", "미배정", "네이버자동완성", "예비 팀",
                "쿠팡파트너스", "셀프마케팅", "안티디텍트", "미배정", "셀프배포", "네이버쇼핑", "리워드 오퍼월"]


def hit_face(page, x, y):
    # Apply the actual SVG viewport and browser zoom to a painted point independently of the buttons.
    stage = page.locator(".scenery")
    stage.scroll_into_view_if_needed()
    point = stage.evaluate("""(svg, coords) => {
        const point = new DOMPoint(...coords).matrixTransform(svg.getScreenCTM());
        return [point.x, point.y];
    }""", [x, y])
    page.mouse.click(*point)


def verify(browser, url, width, height, screenshot):
    context = browser.new_context(viewport={"width": width, "height": height})
    failures = []

    def local_only(route):
        if route.request.method != "GET" or urlsplit(route.request.url).netloc != urlsplit(url).netloc:
            failures.append(route.request.url)
            route.abort()
        else:
            route.continue_()

    context.route("**/*", local_only)
    page = context.new_page()
    page.on("pageerror", lambda exc: failures.append(str(exc)))
    page.on("response", lambda res: failures.append(str((res.status, res.url))) if res.status >= 400 else None)
    page.goto(url, wait_until="networkidle")
    expect(page.locator(".pin")).to_have_count(len(CAST))
    expect(page.locator(".pin[data-id=hange]")).to_have_count(1)
    expect(page.locator(".pin img")).to_have_count(0)
    expect(page.locator("#name")).to_have_text("장 키르슈타인")
    expect(page.locator("#boardSource")).to_contain_text("접수 기록 없음")
    expect(page.locator("#groups .job")).to_have_count(0)
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    if width > 950:
        board, plaza, record = [page.locator(selector).bounding_box() for selector in (".board", ".plaza", ".inspector")]
        assert max(abs(height - panel["y"] - panel["height"]) for panel in (board, record)) < 6
        assert record["x"] >= plaza["x"] + plaza["width"]
        assert abs(record["y"] - plaza["y"]) < 5
        if width / height > 1.25:
            assert abs(height - plaza["y"] - plaza["height"]) < 6
            cast = page.locator(".landscape").bounding_box()
            assert cast["width"] >= .90 * plaza["width"]
            assert abs(cast["width"] / cast["height"] - 1108 / 713) < .002
    labels = [f"{unit} / {row[0]}" for unit, row in zip(AFFILIATIONS, CAST, strict=True)]
    assert page.locator(".nameplate:visible").all_text_contents() == labels
    assert page.locator("#member option").all_text_contents() == labels
    layout = page.locator(".nameplate").evaluate_all("""tags => {
        const frame=document.querySelector('.map-frame').getBoundingClientRect();
        const boxes=tags.map(t=>t.getBoundingClientRect());
        return tags.filter((_,i)=>{
            const a=boxes[i];
            return a.left<frame.left || a.top<frame.top || a.right>frame.right || a.bottom>frame.bottom ||
                boxes.slice(i+1).some(b=>a.left<b.right && a.right>b.left && a.top<b.bottom && a.bottom>b.top);
        }).map(t=>t.textContent)
    }""")
    assert not layout, (width,height,layout)
    if screenshot:
        page.screenshot(path=str(screenshot))
    label_switch = page.get_by_role("button", name="이름표", exact=True)
    expect(label_switch).to_have_attribute("aria-pressed", "true")
    portraits = set()
    for name, x, y, activity in CAST:
        hit_face(page, x, y)
        expect(page.locator(".pin[aria-pressed=true] .nameplate b")).to_have_text(name)
        expect(page.locator("#name")).to_contain_text(name)
        expect(page.locator("#campActivity")).to_contain_text(activity)
        portrait = page.locator("#portrait").get_attribute("viewBox")
        assert portrait not in portraits, name
        portraits.add(portrait)
        if name == "장":
            assert portrait == "1308 94 107 141"
        if width <= 950:
            page.get_by_role("button", name="대원 패널 닫기").click()
    label_switch.click()
    expect(label_switch).to_have_attribute("aria-pressed", "false")
    expect(page.locator(".nameplate:visible")).to_have_count(1)
    label_switch.click()
    for name, *_ in CAST:
        page.locator(".nameplate").get_by_text(name,exact=True).click()
        expect(page.locator("#name")).to_contain_text(name)
        if width <= 950:
            page.keyboard.press("Escape")
    page.locator("#expand").click()
    hit_face(page, 879, 456)
    expect(page.locator("#name")).to_have_text("엘빈 스미스")
    expect(page.locator("#expand")).to_have_attribute("aria-pressed", "false")
    page.emulate_media(reduced_motion="reduce")
    expect(page.locator(".council-motion")).to_be_hidden()
    expect(page.locator("#chatPanel")).to_be_visible()
    if width <= 950:
        page.keyboard.press("Escape")
    expect(page.get_by_role("link", name="기존 업무판")).to_have_count(0)
    page.get_by_role("link", name="직원 관리").click()
    expect(page.locator("#staffTitle")).to_be_visible()
    page.get_by_role("link", name="업무판으로").click()
    assert not failures, failures
    context.close()


def verify_static_preview(browser, entry):
    context = browser.new_context(offline=True)
    page = context.new_page()
    page.goto(entry.as_uri())
    expect(page.locator(".read-task")).to_contain_text("75%")
    page.locator(".job[data-task='편집 후보표 작성']").click()
    expect(page.locator("#detail .transcript li")).to_have_count(4)
    expect(page.locator("#detailBody")).to_contain_text("09:12  원문 대조 착수")
    page.locator("#close").click()
    page.locator(".detail-link").click()
    expect(page.locator("#detailTitle")).to_have_text("편집 후보표 작성")
    context.close()


if __name__ == "__main__":
    archive = Path(sys.argv[1]) if len(sys.argv) > 1 else None
    screenshot = Path(sys.argv[2]) if len(sys.argv) > 2 else None
    files = packaged_files(archive, operating=False)
    with TemporaryDirectory() as tmp, VillageServer(files, Path(tmp).resolve()/"fixture.sqlite3") as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            with patch("village_reader.subprocess.Popen") as launch:
                open_window(server.server_port, files)
                url = launch.call_args.args[0][-1].removeprefix("--app=")
                assert url.endswith("/forest.html")
                open_window(server.server_port, {"index.html": b"legacy"})
                assert launch.call_args.args[0][-1].endswith("/#crew")
            with sync_playwright() as driver:
                browser = driver.chromium.launch(channel="chrome", headless=True)
                preview = archive.resolve().with_suffix("") / "forest.html" if archive else HANDOFF / "design-preview/forest-command/index.html"
                verify_static_preview(browser, preview)
                for w,h in [(1920,960), (1672,941), (1240,1335), (884,780), (580,780), (360,780), (320,780)]:
                    verify(browser, url, w, h, screenshot if w == 1672 else None)
                    print(f"PASS {w}x{h} · 19 faces, 19 nameplates, portraits, dialogs and desktop routes")
                browser.close()
        finally:
            server.shutdown()
            thread.join()
