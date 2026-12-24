"""Regression smoke against the disposable Rust devserver (never production).

Start: pnpm build:student && cargo run --manifest-path apps/desktop/src-tauri/Cargo.toml --features devserver --bin devserver
Run: uv run --with playwright python tests/browser_regressions.py
Requires locally installed Chrome. Visibility changes below are synthetic browser events;
physical phone background/screen-lock delivery needs a separate device check.
"""
import json
import urllib.error
import urllib.parse
import urllib.request
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:8765"


def api(path, data=None, token=None, code=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["x-testor-token"] = token
    if code:
        headers["x-testor-code"] = code
    request = urllib.request.Request(BASE + path, headers=headers,
        data=json.dumps(data).encode() if data is not None else None)
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            raw = response.read().decode()
            try:
                return json.loads(raw)
            except ValueError:
                return raw
    except urllib.error.HTTPError as error:
        return {"http": error.code, "error": error.read().decode()}


def join(name):
    state = api("/api/state")
    return api("/api/join", {"lessonId": state["lesson"]["id"], "name": name})["token"]


def activity(name):
    entry = next(e for e in api("/dev/view")["entries"] if e["name"] == name)
    return entry["progress"]["activity"]


def eventually(page, check):
    for _ in range(50):
        if check():
            return
        page.wait_for_timeout(100)
    assert check(), "condition did not become true"


def visibility(page, hidden):
    page.evaluate("""hidden => {
        Object.defineProperty(document, 'visibilityState', {configurable:true, value:hidden?'hidden':'visible'});
        document.dispatchEvent(new Event('visibilitychange'));
    }""", hidden)


api("/dev/end")
api("/dev/start?mode=open")
api("/dev/work")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    context = browser.new_context(viewport={"width": 390, "height": 844})
    page = context.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    name = "Проверка Событий"
    token = join(name)
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ')')
    page.goto(BASE)
    expect(page.locator(".activity-notice")).to_be_visible()
    eventually(page, lambda: activity(name) is not None)
    page.wait_for_timeout(200)
    visibility(page, True)
    eventually(page, lambda: activity(name)["hidden"])
    page.wait_for_timeout(200)
    visibility(page, False)
    eventually(page, lambda: not activity(name)["hidden"] and activity(name)["hiddenMs"] > 0)
    assert activity(name)["count"] == 1
    page.route("**/api/work/activity", lambda route: route.abort())
    visibility(page, True)
    page.wait_for_timeout(200)
    assert activity(name)["count"] == 1
    page.unroute("**/api/work/activity")
    page.reload()
    eventually(page, lambda: activity(name)["count"] == 2)
    print("PASS visibility push, offline persistence and replay")

    work = api("/api/work/open", {}, token)
    essay = next(q for q in work["questions"] if q["type"] == "essay")
    assert essay["data"]["maxLength"] == 1000
    page.get_by_role("button", name="Вопрос 10", exact=True).click()
    page.locator("textarea").fill("😀" * 1001)
    assert len(page.locator("textarea").input_value()) == 1000
    eventually(page, lambda: len(api("/api/work/open", {}, token)["answers"].get("q10", "")) == 1000)
    assert api("/api/work/answer", {"questionId": "q10", "answer": "я" * 1001}, token)["http"] == 409
    page.route("**/api/work/answer", lambda route: route.fulfill(status=409, json={"error": "Ответ слишком длинный"}))
    page.locator("textarea").fill("Новый ответ")
    expect(page.get_by_text("Ответ не принят: Ответ слишком длинный")).to_be_visible(timeout=5000)
    assert "Нет связи" not in page.locator(".sync").inner_text()
    page.unroute("**/api/work/answer")
    page.locator("textarea").fill("Исправленный ответ")
    eventually(page, lambda: api("/api/work/open", {}, token)["answers"].get("q10") == "Исправленный ответ")
    print("PASS essay Unicode limit and validation feedback")

    page.route("**/api/work/answer", lambda route: route.abort())
    page.get_by_role("button", name="Вопрос 1", exact=True).click()
    page.get_by_role("radio").first.click()
    page.wait_for_timeout(100)
    api("/dev/kick?name=" + urllib.parse.quote(name))
    second = join("Проверка Другой Ученик")
    page.unroute("**/api/work/answer")
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(second) + ')')
    page.reload()
    expect(page.locator(".activity-notice")).to_be_visible()
    page.wait_for_timeout(300)
    assert api("/api/work/open", {}, second)["answers"] == {}
    assert not errors, errors
    print("PASS queued answers isolated after identity reset")
    context.close()

    api("/dev/end")
    api("/dev/start?mode=open")
    api("/dev/work?lock=1")
    token = join("Проверка Подтверждения")
    context = browser.new_context()
    page = context.new_page()
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ')')
    page.goto(BASE)
    expect(page.get_by_role("radio").first).to_be_visible()
    attempts = [0]

    def lose_ack(route):
        attempts[0] += 1
        if attempts[0] == 1:
            assert route.fetch().status == 200
            route.abort()
        else:
            route.continue_()

    page.route("**/api/work/answer", lose_ack)
    page.get_by_role("radio").first.click()
    page.get_by_role("button", name="Ответить", exact=True).click()
    eventually(page, lambda: attempts[0] >= 2)
    expect(page.locator(".sync")).not_to_contain_text("Нет связи")
    page.get_by_role("button", name="Сдать работу", exact=True).click()
    page.get_by_role("dialog").get_by_role("button", name="Сдать работу", exact=True).click()
    expect(page.get_by_text("Результат появится здесь сам")).to_be_visible()
    api("/dev/work_end")
    expect(page.locator(".grade")).to_be_visible()
    print("PASS lost acknowledgement of locked answer and submit")

    report = api("/api/work/result", token=token)
    calls = [0]

    def revised_result(route):
        calls[0] += 1
        route.fulfill(json={**report, "score": 13, "percent": 100, "grade": 5})

    page.route("**/api/work/result", revised_result)
    api("/dev/release")
    expect(page.locator(".grade")).to_have_text("5")
    assert calls[0] > 0
    print("PASS result refresh after teacher event without page reload")
    context.close()

    api("/dev/end")
    api("/dev/start?mode=open")
    api("/dev/work")
    token = join("Проверка Завершения")
    context = browser.new_context()
    page = context.new_page()
    # Set the token once, so reload cannot accidentally restore an invalidated identity.
    page.goto(BASE)
    page.evaluate("t => localStorage.setItem('testor.token', t)", token)
    page.reload()
    expect(page.locator(".activity-notice")).to_be_visible()
    page.wait_for_timeout(300)
    page.route("**/api/work/activity", lambda route: route.abort())
    visibility(page, True)
    page.wait_for_timeout(150)
    api("/dev/end")
    expect(page.get_by_text("Урок завершён", exact=True)).to_be_visible()
    page.wait_for_function("localStorage.getItem('testor.token') === null")
    page.unroute("**/api/work/activity")
    page.reload()
    eventually(page, lambda: page.evaluate("""Object.entries(localStorage)
        .filter(([k]) => k.startsWith('testor.visibility.'))
        .every(([, value]) => JSON.parse(value).events.length === 0)"""))
    print("PASS late activity replay after lesson end and token removal")
    context.close()
    browser.close()

api("/dev/end")
api("/dev/start?mode=named&code=1")
api("/dev/work?for=")
code = api("/dev/view")["works"][0]["joinCode"]
state = api("/api/state", code=code)
for student in state["roster"][:2]:
    result = api("/api/join", {"lessonId": state["lesson"]["id"], "studentId": student["studentId"], "code": code})
    assert "token" in result, result
assert len(api("/api/state", code=code)["roster"]) == len(state["roster"])
api("/dev/end")
print("PASS free work QR stays available to multiple pupils")

# ── Печатный код кабинета: плакат сканируют до урока, урок начинается с него ──
room = api("/dev/room?label=" + urllib.parse.quote("Кабинет 302") + "&code=TEST2")
assert not room.startswith("Err"), room
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    # Урока нет — телефон на плакате показывает ожидание, не ошибку.
    page.goto(f"{BASE}/{room.split()[1]}")
    expect(page.get_by_text("Урок ещё")).to_be_visible()
    # Урок начинается с этого же кода — страница сама переходит к подписи.
    api("/dev/end")
    api("/dev/start?mode=open&room=1&code=1")
    eventually(page, lambda: page.locator("#student-name").count() > 0)
    page.fill("#student-name", "Плакат Кабинета")
    page.click("form.enter button")
    eventually(page, lambda: page.get_by_text("Ждём начала работы").count() > 0)
    assert "Плакат Кабинета" in [e["name"] for e in api("/dev/view")["entries"]]
    assert errors == [], errors
    browser.close()
api("/dev/end")
print("PASS printed room code waits before lesson and joins when it starts")

# ── Результат: без разбора — только балл и счёт; с разбором — правильные ответы ──
api("/dev/end")
api("/dev/start?mode=open")
api("/dev/work")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    context = browser.new_context(viewport={"width": 390, "height": 844})
    page = context.new_page()
    token = join("Разбор Выключенный")
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ")")
    page.goto(BASE)
    expect(page.locator(".work")).to_be_visible()
    page.get_by_role("button", name="Сдать работу", exact=True).click()
    page.get_by_role("dialog").get_by_role("button", name="Сдать работу", exact=True).click()
    # Пока работа идёт, балла нет: по нему можно было бы подобрать ответы.
    expect(page.get_by_text("Результат появится здесь сам")).to_be_visible()
    assert "error" in api("/api/work/result", token=token)
    assert page.locator(".grade").count() == 0
    api("/dev/work_end")
    expect(page.locator(".grade")).to_be_visible()
    # Разбор по умолчанию выключен: деталей нет, только балл, счёт и подсказка до оценки.
    report = api("/api/work/result", token=token)
    assert report["questions"] == [] and report["right"] >= 0
    assert page.locator("button", has_text="Разбор по вопросам").count() == 0
    expect(page.get_by_text("не хватило")).to_be_visible()
    # С включённым разбором: кнопка появляется, в разборе подписаны правильные варианты.
    api("/dev/work?show")
    eventually(page, lambda: page.locator(".grade").count() == 0)
    page.get_by_role("button", name="Сдать работу", exact=True).click()
    page.get_by_role("dialog").get_by_role("button", name="Сдать работу", exact=True).click()
    api("/dev/work_end")
    page.get_by_role("button", name="Разбор по вопросам").click()
    expect(page.locator(".review")).to_be_visible()
    expect(page.get_by_text("верный").first).to_be_visible()
    browser.close()
api("/dev/end")
print("PASS result without review shows score only, with review shows correct answers")

# ── «Проснись!»: звонок учителя показывает «ВНИМАНИЕ» на пару секунд ──
api("/dev/end")
api("/dev/start?mode=open")
api("/dev/work")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    context = browser.new_context(viewport={"width": 390, "height": 844})
    page = context.new_page()
    token = join("Разбуженный Ученик")
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ")")
    page.goto(BASE)
    expect(page.locator(".work")).to_be_visible()
    api("/dev/wake?name=" + urllib.parse.quote("Разбуженный"))
    expect(page.get_by_text("ВНИМАНИЕ", exact=True)).to_be_visible()
    # Красный треугольник на оверлее.
    expect(page.locator(".wake-up-icon svg")).to_be_visible()
    # Оверлей исчезает сам.
    eventually(page, lambda: page.get_by_text("ВНИМАНИЕ", exact=True).count() == 0)
    assert page.locator(".work").is_visible(), "после оверлея работа на месте"
    browser.close()
api("/dev/end")
print("PASS wake up shows VNIMANIE overlay with triangle and hides it by itself")

# ── Связь пропала до конца работы: ответ не теряется, но сам не засчитывается ──
for ending, told in (("/dev/work_end", "Пришли после конца работы ответы: 1"), ("/dev/end", "Пришли после конца работы ответы: 1")):
    api("/dev/end")
    api("/dev/start?mode=open")
    api("/dev/work")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel="chrome", headless=True)
        context = browser.new_context(viewport={"width": 390, "height": 844})
        page = context.new_page()
        token = join("Поздний Ответ")
        page.goto(BASE)
        page.evaluate("t => localStorage.setItem('testor.token', t)", token)
        page.reload()
        expect(page.locator(".work")).to_be_visible()
        # Ответы не уходят, а остальная связь есть — так же, как при обрыве прямо перед концом.
        page.route("**/api/work/answer", lambda route: route.abort())
        page.route("**/api/work/late", lambda route: route.abort())
        page.get_by_role("radio").first.click()
        page.wait_for_timeout(200)
        api(ending)
        eventually(page, lambda: page.locator(".work").count() == 0)
        expect(page.get_by_text("Отправляем их учителю").or_(page.get_by_text("отправляем ответы"))).to_be_visible(timeout=10000)
        page.unroute("**/api/work/late")
        expect(page.get_by_text(told)).to_be_visible(timeout=10000)
        assert page.evaluate("Object.keys(localStorage).filter(k => k.startsWith('testor.pending.')).length") == 0
        browser.close()
    if ending == "/dev/work_end":
        entry = next(e for e in api("/dev/view")["entries"] if e["name"] == "Поздний Ответ")
        assert entry["progress"]["lateAnswers"] == 1 and entry["progress"]["score"] == 0, entry["progress"]
api("/dev/end")
print("PASS late answers reach the teacher, are not counted and the pupil is told")

# ── Пока ответ отправляется, ученику не говорят, что страницу можно закрыть; пометка переживает перезагрузку ──
api("/dev/start?mode=open")
api("/dev/work?results=immediate&show=1")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    context = browser.new_context(viewport={"width": 390, "height": 844})
    page = context.new_page()
    token = join("Медленный Ответ")
    page.goto(BASE)
    page.evaluate("t => localStorage.setItem('testor.token', t)", token)
    page.reload()
    expect(page.locator(".work")).to_be_visible()
    order = []
    held = []
    page.on("request", lambda r: order.append(r.url.rsplit("/", 1)[-1]) if "/api/work/" in r.url else None)
    page.route("**/api/work/answer", lambda route: route.abort())
    page.route("**/api/work/late", lambda route: held.append(route))
    page.get_by_role("radio").first.click()
    page.wait_for_timeout(200)
    api("/dev/work_end")
    eventually(page, lambda: held)
    expect(page.get_by_text("Не ушли до конца работы ответы: 1")).to_be_visible()
    page.wait_for_timeout(500)
    assert "result" not in order, "разбор запрошен раньше, чем ушли ответы"
    held[0].continue_()
    expect(page.locator(".result-head")).to_be_visible(timeout=10000)
    api("/dev/end")
    expect(page.get_by_text("Урок завершён")).to_be_visible(timeout=10000)
    page.reload()
    expect(page.get_by_text("Пришли после конца работы ответы: 1")).to_be_visible(timeout=10000)
    browser.close()
print("PASS slow late delivery: no early goodbye, no early report, note survives reload")

# ── Сброс: «продолжит» возвращает ответы и недосланные уходы, «заново» — нет ──
for over in (False, True):
    api("/dev/start?mode=open")
    api("/dev/work")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel="chrome", headless=True)
        context = browser.new_context(viewport={"width": 390, "height": 844})
        page = context.new_page()
        token = join("Вернувшийся Ученик")
        page.goto(BASE)
        page.evaluate("t => localStorage.setItem('testor.token', t)", token)
        page.reload()
        expect(page.locator(".work")).to_be_visible()
        page.get_by_role("radio").first.click()
        eventually(page, lambda: api("/dev/view")["entries"][0]["progress"]["answered"] == 1)
        page.route("**/api/work/activity", lambda route: route.abort())
        visibility(page, True)
        page.wait_for_timeout(50)
        visibility(page, False)
        page.wait_for_timeout(100)
        api("/dev/kick?name=" + urllib.parse.quote("Вернувшийся") + ("&over=1" if over else ""))
        expect(page.locator(".work")).to_have_count(0, timeout=10000)
        page.unroute("**/api/work/activity")
        token = join("Вернувшийся Ученик")
        page.evaluate("t => localStorage.setItem('testor.token', t)", token)
        page.reload()
        expect(page.locator(".work")).to_be_visible(timeout=10000)
        expected = (0, 0) if over else (1, 1)
        def progress():
            p = api("/dev/view")["entries"][0]["progress"]
            return p and (p["answered"], p["activity"]["count"])
        eventually(page, lambda: progress() == expected)
        browser.close()
    api("/dev/end")
print("PASS reset: continued work keeps answers and unsent leaves, started over is clean")

# Код кабинета бывает от 3 до 10 знаков: плакат с любым открывает урок.
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    for label, code in (("3", "302"), ("2", "KABINET30"), ("1", "KABINET302")):  # урок берёт первый по названию
        room = api("/dev/room?label=" + label + "&code=" + code)
        assert not room.startswith("Err"), room
        api("/dev/start?mode=open&room=1&code=1")
        page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
        page.goto(f"{BASE}/{code}")
        eventually(page, lambda: page.locator("#student-name").count() > 0)
        api("/dev/end")
    browser.close()
print("PASS room codes of 3, 9 and 10 characters open the lesson")

# Две вкладки одной работы: старый ответ не вытесняет новый, скрытая вкладка — не уход.
api("/dev/start?mode=open")
api("/dev/work")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    context = browser.new_context(viewport={"width": 390, "height": 844})
    name = "Две Вкладки"
    token = join(name)
    context.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ')')
    first, second = context.new_page(), context.new_page()
    for tab in (first, second):
        tab.goto(BASE)
        expect(tab.locator(".work")).to_be_visible()
    first.route("**/api/work/answer", lambda route: route.abort())
    first.get_by_role("radio").nth(0).click()
    second.get_by_role("radio").nth(1).click()
    saved = lambda: api("/api/work/open", {}, token)["answers"].get("q1")
    eventually(second, lambda: saved() is not None)
    newer = saved()
    first.unroute("**/api/work/answer")
    first.wait_for_timeout(2500)
    assert saved() == newer, (saved(), newer)
    before = activity(name)["count"]
    visibility(second, False)
    visibility(first, True)
    second.wait_for_timeout(500)
    assert activity(name)["count"] == before
    visibility(second, True)
    eventually(second, lambda: activity(name)["count"] == before + 1)
    browser.close()
api("/dev/end")
print("PASS two tabs: older answer does not replace newer, hidden tab is not a leave")

# Окно поверх страницы — слабый признак: виден учителю, но уходом не считается. Клавиатура и поворот — не признак.
api("/dev/start?mode=open")
api("/dev/work")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    name = "Окно Поверх"
    token = join(name)
    context = browser.new_context(viewport={"width": 390, "height": 844})
    context.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ')')
    page = context.new_page()
    page.goto(BASE)
    expect(page.locator(".work")).to_be_visible()
    watch = lambda: next(e for e in api("/dev/view")["entries"] if e["name"] == name)["progress"]["watch"]
    lose = lambda ms: (page.evaluate("dispatchEvent(new Event('blur'))"), page.wait_for_timeout(ms), page.evaluate("dispatchEvent(new Event('focus'))"))
    page.evaluate("document.body.insertAdjacentHTML('beforeend', '<input id=probe>'); document.querySelector('#probe').focus()")
    lose(1300)
    page.set_viewport_size({"width": 844, "height": 390})
    page.set_viewport_size({"width": 390, "height": 500})
    page.wait_for_timeout(2500)
    assert watch()["blurs"] == [], watch()
    page.evaluate("document.querySelector('#probe').remove()")
    lose(1300)
    eventually(page, lambda: len(watch()["blurs"]) == 1)
    seen = watch()
    assert seen["blurs"][0]["ms"] >= 1300 and seen["blurs"][0]["question"] == 1, seen
    assert seen["leaves"] == 0 and seen["episodes"] == [] and activity(name)["count"] == 0, seen
    browser.close()
api("/dev/end")
print("PASS window over the page is a weak sign, keyboard and rotation are not")

# Интернет на телефоне: удачный запрос виден учителю, неудачный — ничего не значит, без адреса запросов нет.
# Адрес подменён в браузере: наружу тест не ходит.
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    for probe in ("", "&probe=" + urllib.parse.quote("https://probe.test/x", safe="")):
        api("/dev/start?mode=open")
        api("/dev/work?timer=5" + probe)
        name = "Мобильный Интернет"
        token = join(name)
        context = browser.new_context(viewport={"width": 390, "height": 844})
        context.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ')')
        page = context.new_page()
        outside, reachable = [], [False]
        def answer(route):
            outside.append(route.request.url)
            route.fulfill(status=204) if reachable[0] else route.abort()
        page.route(lambda url: not url.startswith(BASE), answer)
        page.goto(BASE)
        expect(page.locator(".work")).to_be_visible()
        view = lambda: api("/dev/view")
        watch = lambda: next(e for e in view()["entries"] if e["name"] == name)["progress"]["watch"]
        if not probe:
            page.wait_for_timeout(1500)
            assert outside == [] and view()["internet"] is None, outside
            expect(page.locator(".activity-notice")).not_to_contain_text("интернет")
        else:
            expect(page.locator(".activity-notice")).to_contain_text("есть интернет")
            eventually(page, lambda: len(outside) == 1)
            page.wait_for_timeout(500)
            assert watch()["internet"] == [] and view()["internet"] == {"confirmed": False, "found": 0, "of": 1}, view()["internet"]
            visibility(page, True)
            page.wait_for_timeout(1200)
            reachable[0] = True
            page.route("**/api/work/activity", lambda route: route.fulfill(status=503))
            visibility(page, False)
            # Программа недоступна, страницу перезагрузили: удача не потерялась.
            page.wait_for_timeout(300)
            assert watch()["internet"] == []
            page.unroute("**/api/work/activity")
            reachable[0] = False
            page.reload()
            eventually(page, lambda: len(watch()["internet"]) == 1)
            assert watch()["episodes"][0]["internet"] is True, watch()
            assert view()["internet"] == {"confirmed": True, "found": 1, "of": 1}
            assert len(set(outside)) == len(outside) >= 3 and all(u.startswith("https://probe.test/x?n=") for u in outside), outside
        context.close()
        api("/dev/end")
    browser.close()
print("PASS internet on the phone is noticed after return, nothing is asked outside without an address")

# ── Подготовка телефона: ученик подтверждает, учитель видит, перезагрузка не сбрасывает ──
api("/dev/end")
api("/dev/start?mode=open")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(join("Готовый Телефон")) + ")")
    page.add_init_script("window.testorSockets = []; window.WebSocket = class extends WebSocket { constructor(u) { super(u); testorSockets.push(this); } };")
    ready = lambda: api("/dev/view")["entries"][0]["ready"]
    page.goto(BASE)
    expect(page.get_by_text("Включите авиарежим")).to_be_visible()
    assert not ready()
    # Нажал без связи — дойдёт, когда связь вернётся.
    page.route("**/api/ready", lambda route: route.abort())
    page.get_by_role("button", name="Всё готово").click()
    expect(page.get_by_text("Телефон готов")).to_be_visible()
    page.wait_for_timeout(300)
    assert not ready()
    page.unroute("**/api/ready")
    eventually(page, ready)
    page.reload()
    expect(page.get_by_text("Телефон готов")).to_be_visible()
    # Короткий обрыв: программу могли перезапустить, поэтому готовность сообщается снова.
    sent = []
    page.on("request", lambda r: sent.append(1) if r.url.endswith("/api/ready") else None)
    page.wait_for_timeout(500)
    sent.clear()
    page.evaluate("window.testorSockets.forEach(ws => ws.close())")
    eventually(page, lambda: len(sent) == 1)
    # Работа открывается сама и у готовых, и у неготовых.
    api("/dev/work")
    expect(page.get_by_text("Телефон готов")).to_have_count(0)
    browser.close()
api("/dev/end")
print("PASS phone readiness is confirmed by the pupil and seen by the teacher")

# ── «Проснись!»: показано считается отдельно, скрытой странице — после возвращения; отписаться от начатой работы нельзя ──
api("/dev/end")
api("/dev/start?mode=open")
api("/dev/work")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    token = join("Спящий Ученик")
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ")")
    page.goto(BASE)
    expect(page.locator(".work")).to_be_visible()
    counts = lambda: [api("/dev/view")["entries"][0][k] for k in ("warnings", "warningsShown")]
    wake = lambda: api("/dev/wake?name=" + urllib.parse.quote("Спящий"))
    wake()
    eventually(page, lambda: counts() == [1, 1])
    expect(page.get_by_text("ВНИМАНИЕ", exact=True)).to_have_count(0)
    visibility(page, True)
    wake()
    page.wait_for_timeout(3000)
    assert counts() == [2, 1], counts()
    visibility(page, False)
    expect(page.get_by_text("ВНИМАНИЕ", exact=True)).to_be_visible()
    eventually(page, lambda: counts() == [2, 2])
    status = page.evaluate("""t => fetch("/api/leave", { method: "POST", headers: { "x-testor-token": t } }).then(r => r.status)""", token)
    assert status == 409, status
    assert [e["name"] for e in api("/dev/view")["entries"]] == ["Спящий Ученик"]
    browser.close()
api("/dev/end")
print("PASS shown wake-ups are counted apart, started work cannot be left")

# ── «Проснись!» телефону без связи: появится один раз, когда он вернётся; потерянное подтверждение дойдёт повтором ──
api("/dev/start?mode=open")
api("/dev/work")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    token = join("Уснувший Ученик")
    page.goto(BASE)
    page.evaluate("t => localStorage.setItem('testor.token', t)", token)
    page.reload()
    expect(page.locator(".work")).to_be_visible()
    counts = lambda: [api("/dev/view")["entries"][0][k] for k in ("warnings", "warningsShown")]
    page.goto("about:blank")
    for _ in range(2):
        api("/dev/wake?name=" + urllib.parse.quote("Уснувший"))
    assert counts() == [2, 0], counts()
    reports = [0]

    def lose_first(route):
        reports[0] += 1
        route.abort() if reports[0] == 1 else route.continue_()

    page.route("**/api/wake-shown", lose_first)
    # Сколько раз оверлей появлялся, считает сама страница.
    page.add_init_script("""window.overlays = 0; new MutationObserver(list => list.forEach(m => m.addedNodes.forEach(n => {
        if (n.classList?.contains("wake-up")) window.overlays++; }))).observe(document, { childList: true, subtree: true })""")
    page.goto(BASE)
    expect(page.get_by_text("ВНИМАНИЕ", exact=True)).to_be_visible()
    expect(page.get_by_text("ВНИМАНИЕ", exact=True)).to_have_count(0)
    visibility(page, True)
    visibility(page, False)
    eventually(page, lambda: counts() == [2, 2])
    assert reports[0] == 2, reports
    page.wait_for_timeout(1000)
    assert page.evaluate("window.overlays") == 1
    browser.close()
api("/dev/end")
print("PASS wake-up missed without connection is shown once on return")

# ── Помехи списыванию: вопрос не выделить, на скрытой странице он прозрачен, ввод не страдает ──
api("/dev/end")
api("/dev/start?mode=open")
api("/dev/work?mark=1")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(join("Водяной Знак")) + ")")
    page.goto(BASE)
    question = page.locator(".question")
    expect(question).to_be_visible()
    assert "%D0%92%D0%BE%D0%B4%D1%8F%D0%BD%D0%BE%D0%B9" in page.locator(".watermark").evaluate("e => e.style.backgroundImage")
    question.locator("h2").dblclick()
    assert page.evaluate("getSelection().toString()") == ""
    # Узор не перехватывает нажатия.
    page.locator(".opt").first.click()
    expect(page.locator('.qmap button[aria-label="Вопрос 1, отвечен"]')).to_have_count(1)
    # Поле ввода: текст, выделение и фокус переживают уход.
    fields = ".question input[type=text], .question textarea, .question input:not([type])"
    for i in range(page.locator(".qmap button").count()):
        page.locator(".qmap button").nth(i).click()
        if page.locator(fields).count():
            break
    field = page.locator(fields).first
    field.fill("ответ")
    field.select_text()
    assert field.evaluate("e => e.selectionEnd - e.selectionStart") == 5
    visibility(page, True)
    assert question.evaluate("e => getComputedStyle(e).opacity") == "0"
    visibility(page, False)
    assert question.evaluate("e => getComputedStyle(e).opacity") == "1"
    assert field.input_value() == "ответ" and field.evaluate("e => e === document.activeElement")
    browser.close()
api("/dev/end")
print("PASS question cannot be selected, is blank while hidden, input still works")

# ── Работа открывается сама после сбоя; черновик переживает перезагрузку; подписанный входит по QR работы ──
api("/dev/end")
api("/dev/start?mode=open&code=1")
api("/dev/work?lock=1&for=")
view = api("/dev/view")
code = view["works"][0]["joinCode"]
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    lesson = view["lesson"]
    token = api("/api/join", {"lessonId": lesson["id"], "name": "Подписан Заранее", "code": lesson["joinCode"]})["token"]
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ")")
    page.goto(BASE)
    expect(page.get_by_text("Подписан Заранее").or_(page.get_by_text("Заранее"))).to_be_visible()
    assert api("/api/state", token=token)["work"] is None
    tries = [0]

    def fail_twice(route):
        tries[0] += 1
        if tries[0] == 1:
            route.abort()
        elif tries[0] == 2:
            route.fulfill(status=500, json={"error": "Сбой"})
        else:
            route.continue_()

    page.route("**/api/work/open", fail_twice)
    page.goto(f"{BASE}/{code}")
    expect(page.get_by_role("heading", name="Работа пока не открылась")).to_be_visible()
    expect(page.get_by_role("radio").first).to_be_visible(timeout=10000)
    page.get_by_role("radio").nth(1).click()
    expect(page.get_by_text("нажмите «Ответить»")).to_be_visible()
    page.reload()
    expect(page.get_by_role("radio").nth(1)).to_have_attribute("aria-checked", "true")
    assert api("/api/work/open", {}, token)["answers"] == {}, "черновик учителю не уходит"
    page.get_by_role("button", name="Сдать работу", exact=True).click()
    expect(page.get_by_role("dialog").get_by_text("Не нажато «Ответить»")).to_be_visible()
    page.get_by_role("button", name="Вернуться к вопросам").click()
    page.get_by_role("button", name="Ответить", exact=True).click()
    eventually(page, lambda: len(api("/api/work/open", {}, token)["answers"]) == 1)
    browser.close()
api("/dev/end")
print("PASS work opens by itself after failures, draft survives reload, signed pupil enters by work QR")

# ── Разбор «после конца работы»: до него нет и балла ──────────────
api("/dev/end")
api("/dev/start?mode=open")
api("/dev/work?show")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    token = join("Разбор Позже")
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ")")
    page.goto(BASE)
    expect(page.locator(".work")).to_be_visible()
    page.get_by_role("button", name="Сдать работу", exact=True).click()
    page.get_by_role("dialog").get_by_role("button", name="Сдать работу", exact=True).click()
    expect(page.get_by_text("появится здесь сам")).to_be_visible()
    assert "questions" not in api("/api/work/result", token=token)
    assert page.get_by_role("button", name="Разбор по вопросам").count() == 0
    api("/dev/work_end")
    page.get_by_role("button", name="Разбор по вопросам").click(timeout=10000)
    expect(page.get_by_text("верный").first).to_be_visible()
    browser.close()
api("/dev/end")
print("PASS review with the key opens by itself only after the work ends")

# ── «Когда я открою»: после конца работы результат ждёт кнопки учителя ──
api("/dev/start?mode=open")
api("/dev/work?results=manual")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    page = browser.new_context(viewport={"width": 390, "height": 844}).new_page()
    token = join("Ждёт Учителя")
    page.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ")")
    page.goto(BASE)
    page.get_by_role("button", name="Сдать работу", exact=True).click()
    page.get_by_role("dialog").get_by_role("button", name="Сдать работу", exact=True).click()
    expect(page.get_by_text("когда учитель его откроет")).to_be_visible()
    api("/dev/work_end")
    eventually(page, lambda: api("/api/state", token=token)["work"]["active"] is False)
    page.wait_for_timeout(1000)
    assert page.locator(".grade").count() == 0
    api("/dev/release")
    expect(page.locator(".grade")).to_be_visible()
    browser.close()
api("/dev/end")
print("PASS manual results wait for the teacher after the work ends")

# ── Запрет перевыбора в двух вкладках: устаревшая показывает принятый ответ и не мешает сдать ──
api("/dev/end")
api("/dev/start?mode=open")
api("/dev/work?lock=1")
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(channel="chrome", headless=True)
    context = browser.new_context(viewport={"width": 390, "height": 844})
    token = join("Две Вкладки")
    context.add_init_script('localStorage.setItem("testor.token",' + json.dumps(token) + ")")
    first, second = context.new_page(), context.new_page()
    for page in (first, second):
        page.goto(BASE)
        expect(page.get_by_role("radio").first).to_be_visible()
    first.get_by_role("radio").nth(0).click()
    first.get_by_role("button", name="Ответить", exact=True).click()
    eventually(first, lambda: len(api("/api/work/open", {}, token)["answers"]) == 1)
    accepted = api("/api/work/open", {}, token)["answers"]
    second.get_by_role("radio").nth(1).click()
    second.get_by_role("button", name="Ответить", exact=True).click()
    eventually(second, lambda: second.evaluate("Object.keys(localStorage).filter(k => k.startsWith('testor.pending')).length") == 0)
    assert api("/api/work/open", {}, token)["answers"] == accepted
    second.get_by_role("button", name="Сдать работу", exact=True).click()
    second.get_by_role("dialog").get_by_role("button", name="Сдать работу", exact=True).click()
    expect(second.get_by_role("heading", name="Работа сдана")).to_be_visible()
    browser.close()
api("/dev/end")
print("PASS stale tab with locked answers shows the accepted one and can submit")
