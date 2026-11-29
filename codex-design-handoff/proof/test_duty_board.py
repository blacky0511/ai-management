"""Run against the offline source or the packaged village, without employee connections."""
import sys
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


def verify(browser, page_path, width, height):
    context = browser.new_context(viewport={"width": width, "height": height}, offline=True)
    page = context.new_page()
    errors, external = [], []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("request", lambda request: external.append(request.url) if request.url.startswith(("http:", "https:", "ws:", "wss:")) else None)
    compact = width <= 960
    page.goto(page_path.as_uri())
    if compact:
        expect(page.locator("#gate")).to_be_hidden()
        board_box = page.locator(".duty-board").bounding_box()
        yard_box = page.locator(".assembly-yard").bounding_box()
        assert board_box["y"] < yard_box["y"]
        assert page.locator("#boardSummary").bounding_box()["y"] + page.locator("#boardSummary").bounding_box()["height"] <= height
    else:
        expect(page.locator("#gate")).to_be_visible()
        page.locator("#enter").click()
    expect(page.locator("#assembly")).to_be_visible()
    members = page.locator("#projectLine button")
    expect(members).to_have_count(12)
    expect(page.locator("#commandLine button")).to_have_count(2)
    expect(page.locator("#researchLine button")).to_have_count(1)
    officers = page.locator(".officer-posts button")
    assert officers.locator("strong").all_text_contents() == ["리바이", "엘빈", "한지"]
    boxes = [button.bounding_box() for button in officers.all()]
    centers = [box["x"] + box["width"] / 2 for box in boxes]
    yard = page.locator(".assembly-yard").bounding_box()
    assert centers[0] < centers[1] < centers[2]
    assert abs(centers[1] - yard["x"] - yard["width"] / 2) <= 2
    cadets = {"에렌", "애니", "라이너", "베르톨트", "유미르"}
    names = page.locator(".assembly-yard button strong").all_text_contents()
    assert all(names.count(name) == 1 for name in cadets)
    for member in page.locator("#cadetLine button").all():
        name = member.locator("strong").inner_text()
        member.click()
        expect(page.locator("#panelTitle")).to_contain_text(name)
        expect(page.locator("#panelBody")).to_contain_text("104기")
        page.locator("#panelClose").click()
    page.locator("#plazaWalk").click()
    assert cadets <= set(page.locator("#hotspots .nameplate").all_text_contents())
    page.locator('#routes [data-place="plaza"]').click()
    for member in members.all():
        name = member.locator("strong").inner_text()
        member.click()
        expect(page.locator("#dutyName")).to_contain_text(name)
        if member.get_attribute("data-project") == "press":
            expect(page.locator("#operatingProof")).to_be_visible()
        else:
            expect(page.locator("#dutyScope")).to_contain_text("실직원 상태 미연결")
            expect(page.locator("#operatingProof")).to_be_hidden()
    page.locator("#pressProofOpen").click()
    proof = page.locator("#operatingProof")
    for stage in ("전용 직원", "직원 수신", "실제 착수", "직원 제출", "팀장 3 검수", "엘빈 인수", "원래 엘빈 방 답장"):
        expect(proof.get_by_text(stage, exact=True)).to_be_visible()
    page.locator(".training-records > summary").click()
    photo = page.locator("#projectLine img").first
    assert photo.evaluate("element => element.complete && element.naturalWidth > 0")
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    board = page.locator("#dutyGroups")
    expect(board.locator("details")).to_have_count(4)
    board.get_by_role("button", name="금액 표시 점검", exact=False).click()
    selected = page.locator("#dutyHistory [aria-current]")
    expect(selected).to_contain_text("FUN-08fce6b6700e4ba4")
    selected.click()
    expect(page.locator("#panelBody")).to_contain_text("팀장 3")
    expect(page.locator("#panelBody code")).to_have_text("877340c2457987598736117d5c298333af9fc5b57b14bb337c3f97ca4e0eeb6a")
    page.locator("#panelClose").click()
    board.get_by_role("button", name="환불 반올림", exact=False).click()
    expect(page.locator("#panelBody")).to_contain_text("배정 0건")
    page.locator("#panelClose").click()
    page.locator("#messageOpen").click()
    if compact:
        expect(page.locator("#orderForm")).to_be_hidden()
        expect(page.locator(".channel-note")).to_contain_text("텔레그램 엘빈 방")
        page.locator("#panelClose").click()
        page.locator("#dutyBack").click()
        expect(page.locator("#modelOpen")).to_be_hidden()
        assert not errors and not external, (errors, external)
        context.close()
        return
    page.locator("#panelClose").click()
    page.locator("#dutyBack").click()
    page.locator("#modelOpen").click()
    model_list = page.evaluate("Object.keys(villageSnapshot.catalog.gpt)")
    assert [o.get_attribute("value") for o in page.locator("#defaultGpt option").all()] == model_list
    for slug in model_list:
        page.locator("#defaultGpt").select_option(slug)
        levels = page.evaluate("s => villageSnapshot.catalog.gpt[s].efforts", slug)
        assert [o.inner_text() for o in page.locator("#defaultEffort option").all()] == levels
    expect(page.locator("#defaultDeepseek option")).to_have_count(2)
    page.locator("#defaultGpt").select_option("gpt-6.2-astra")
    page.locator("#defaultEffort").select_option("ultra")
    page.locator("#defaultDeepseek").select_option("combo/ds1017")
    page.locator("#modelForm button").click()
    page.reload()
    page.locator("#enter").click()
    page.locator("#modelOpen").click()
    expect(page.locator("#defaultEffort")).to_have_value("ultra")
    page.locator("#panelClose").click()
    page.locator("#deskOrder").click()
    page.locator("#orderModelOptions summary").click()
    page.locator("#overrideModels").check()
    page.locator("#orderGpt").select_option("gpt-6-luna")
    expect(page.locator("#orderEffort")).not_to_have_value("ultra")
    page.locator("#orderDeepseek").select_option("deepseek-v4.1-flash")
    page.locator("#orderText").fill("모델 조합 확인")
    page.locator("#orderForm button[type=submit]").click()
    captured = page.locator(".intake-models").inner_text()
    assert "Luna" in captured and "Flash" in captured, captured
    expect(page.locator("#overrideModels")).not_to_be_checked()
    page.locator("#orderText").fill("기본 조합 확인")
    page.locator("#orderForm button[type=submit]").click()
    expect(page.locator(".intake-models")).to_contain_text("ultra")
    expect(page.locator(".intake-models")).to_contain_text("Max")
    page.locator("#panelClose").click()
    page.locator("#modelOpen").click()
    page.locator("#defaultEffort").select_option("low")
    page.locator("#modelForm button").click()
    page.locator("#panelClose").click()
    page.locator("#deskOrder").click()
    page.locator("#orderReceipt select").select_option("1")
    expect(page.locator(".intake-models")).to_have_text(captured)
    page.reload()
    page.locator("#enter").click()
    page.locator(".training-records > summary").click()
    page.locator("#messageOpen").click()
    page.locator("#orderProject").select_option("partners")
    expect(page.locator("#orderModelOptions")).to_be_hidden()
    page.locator("#orderText").fill("표시 기준 <확인>")
    page.locator("#orderRoute").select_option("escalate")
    page.locator("#orderForm button[type=submit]").click()
    expect(page.locator("#orderReceipt")).to_contain_text("한지 소집")
    page.locator("#panelClose").click()
    owner = page.locator('#projectLine [data-project="partners"]')
    expect(owner).to_contain_text("연습 배정 1건")
    expect(members.filter(has_text="연습 배정")).to_have_count(1)
    page.locator("#messageOpen").click()
    page.locator("#orderProject").select_option("partners")
    page.locator("#orderText").fill("두 번째 연습")
    page.locator("#orderForm button[type=submit]").click()
    page.locator("#panelClose").click()
    expect(owner).to_contain_text("연습 배정 2건")
    expect(owner).to_contain_text("두 번째 연습")
    card = board.get_by_role("button", name="표시 기준 <확인>", exact=False)
    card.click()
    expect(page.locator("#dutyName")).to_contain_text("에렌")
    expect(selected).to_contain_text("훈련 1")
    expect(page.locator("#dutyHistory .duty-card")).to_have_count(2)
    selected.click()
    expect(page.locator("#orderReceipt blockquote")).to_have_text("표시 기준 <확인>")
    page.locator("#panelClose").click()
    page.locator("#dutyBack").click()
    expect(card).to_be_focused()
    owner.focus()
    owner.press("Enter")
    expect(page.locator("#dutyName")).to_be_focused()
    page.locator("#dutyRoom").click()
    expect(page.locator("#world")).to_have_attribute("data-place", "partners")
    expect(page.locator("#assembly")).to_be_hidden()
    page.reload()
    page.locator("#enter").click()
    expect(board.locator("summary").first).to_have_text("맡긴 일 · 0")
    assert not errors, errors
    assert not external, external
    context.close()


if __name__ == "__main__":
    entry = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path(__file__).resolve().parents[1] / "work" / "index.html"
    with sync_playwright() as driver:
        browser = driver.chromium.launch(channel="chrome", headless=True)
        for size in [(1440, 900), (884, 780), (360, 780), (320, 640)]:
            verify(browser, entry, *size)
            print(f"PASS {size[0]}x{size[1]} · offline board and viewport checks")
        browser.close()
