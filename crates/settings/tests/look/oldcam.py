"""Pictures of the old page (settings.html, welcome.js) in a browser with no window: the same data as the new screen
(lookserver.py), the real letters (IBM Plex Sans), 2 pixels to 1.
  python oldcam.py <shots.json> <out folder> [name filter]"""
import json, sys, os, re, urllib.request
from playwright.sync_api import sync_playwright

SHOTS, OUT = sys.argv[1], sys.argv[2]
ONLY = re.compile(sys.argv[3]) if len(sys.argv) > 3 else None
BASE = os.environ.get("LOOK", "http://127.0.0.1:5381")
SCALE = float(os.environ.get("LOOK_SCALE", "1.5"))
STUB = """
window.vfDesktop = {
  displays: async () => [{ id: '2528732444', number: 1, primary: true, label: 'Screen 1 — 1920×1080 (main screen)' }, { id: '2779098405', number: 2, label: 'Screen 2 — 1280×720' }],
  openFolder() {}, openInBrowser() {}, showTutorial: async () => true, openExternal() {}, platform: 'win32',
};
"""


# every piece of text and every box with a look, and where it is seen
LEAVES = """(() => {
  const out = [];
  const W = innerWidth, H = innerHeight;
  const seen = el => { const c = el.closest('.mcol, .side'); const r = el.getBoundingClientRect(); if (!r.width || !r.height || r.bottom < 0 || r.top > H || r.right < 0 || r.left > W) return null; if (getComputedStyle(el).visibility === 'hidden') return null; return r; };
  document.querySelectorAll(document.querySelector('.wc-box') ? '.wc-box, .wc-box *' : 'body *').forEach(el => {
    if (el.closest('script,style,iframe')) return;
    const s = getComputedStyle(el);
    if (el.tagName.toLowerCase() === 'svg') { const r = seen(el); if (r) out.push({ k: 'icon', t: el.parentElement.className || el.parentElement.id || '', r: [r.x, r.y, r.width, r.height] }); return; }
    if (el.closest('svg')) return;
    for (const n of el.childNodes) {
      if (n.nodeType !== 3 || !n.nodeValue.trim()) continue;
      const g = document.createRange(); g.selectNodeContents(n);
      const r = g.getBoundingClientRect();
      if (seen(el) && r.width) out.push({ k: 'text', t: n.nodeValue.trim().slice(0, 60), c: s.color, r: [r.x, r.y, r.width, r.height], f: s.fontSize + ' ' + s.fontWeight });
    }
    const line = parseFloat(s.borderTopWidth) || parseFloat(s.borderBottomWidth) || parseFloat(s.borderLeftWidth), bg = s.backgroundColor !== 'rgba(0, 0, 0, 0)';
    if (line || bg) { const r = seen(el); if (r) out.push({ k: 'box', t: (el.id ? '#' + el.id : '') + '.' + String(el.className || el.tagName).split(' ').join('.'), r: [r.x, r.y, r.width, r.height] }); }
  });
  return out;
})()"""


WTRIM = """() => {
  const ar = document.querySelector('.wc-box') && document.querySelector('.wc-box').dir === 'rtl';
  const g = document.querySelector('[data-guide]');
  if (g) g.parentElement.querySelector('p').innerHTML = ar ? '<b>يفهم Soniox العربية والإنجليزية معًا</b>، ويحتاج إلى الإنترنت، ويكلّف نحو ١٢ سنتًا في الساعة.' : '<b>Soniox understands Arabic and English at once</b>, needs the internet, and costs about 12 cents an hour.';
  const c = [...document.querySelectorAll('.wc-ch')];
  if (c.length === 4) {
    c[0].remove();
    c[2].querySelector('small').textContent = ar ? 'نموذج هذا الكمبيوتر، وهو الاختيار الافتراضي' : 'This PC’s model, the default';
    c[3].style.gridColumn = '1 / -1';
  }
}"""


def scene(d):
    rq = urllib.request.Request(BASE + "/_scene", data=json.dumps(d).encode(), method="POST", headers={"Content-Type": "application/json"})
    urllib.request.urlopen(rq, timeout=10).read()


def main():
    shots = json.load(open(SHOTS, encoding="utf-8"))
    os.makedirs(OUT, exist_ok=True)
    with sync_playwright() as p:
        # (the screen's own scale, as the app's window had it: at 150 % a 1 px border is 1 point of the screen, which
        # the emulated scale of a page does not do)
        b, bkey = None, None
        for s in shots:
            if ONLY and not ONLY.search(s["name"]):
                continue
            scene(s.get("scene", {}))
            key = (s.get("w", 1424), s.get("h", 971), s.get("scale", SCALE))
            if key != bkey:
                if b:
                    b.close()
                b = p.chromium.launch(headless=True, ignore_default_args=["--hide-scrollbars"], args=["--mute-audio", "--disable-background-networking",
                    "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1", "--disable-lcd-text", f"--force-device-scale-factor={key[2]}", f"--window-size={key[0]},{key[1]}"])
                bkey = key
            cx = b.new_context(no_viewport=True)
            cx.route("**/*", lambda r: r.continue_() if r.request.url.startswith(("http://127.0.0.1", "data:", "blob:")) else r.abort())
            pg = cx.new_page()
            pg.add_init_script(STUB)
            if s.get("init"):
                pg.add_init_script(s["init"])
            pg.goto(BASE + s.get("page", "/settings.html"), wait_until="load")
            pg.wait_for_timeout(700)
            pg.evaluate("document.fonts.ready.then(() => 1)")
            if os.environ.get("LOOK_TRIM"):
                # (what the new program left out taken out of the old page too: then all the rest can be measured)
                pg.evaluate("""() => {
                  const st = document.createElement('style'); st.textContent = '.eng[data-v=google]{display:none} .eng[data-v=soniox]{grid-column:1/-1}'; document.head.appendChild(st);
                  const ar = document.documentElement.dataset.ui === 'ar';
                  const e = document.querySelector('.eng[data-v=local] .ed'); if (e) e.textContent = ar ? e.textContent.replace(/تنزيله نحو .*$/, 'ويأتي مع البرنامج.') : e.textContent.replace('About a 0.3 GB download.', 'It comes with the app.');
                  const n = document.querySelector('#sonioxNote p'); if (n) n.innerHTML = ar ? '<b>يفهم Soniox العربية والإنجليزية معًا</b>، ويحتاج إلى الإنترنت، ويكلّف نحو ١٢ سنتًا في الساعة.' : '<b>Soniox understands Arabic and English at once</b>, needs the internet, and costs about 12 cents an hour.';
                  const g = document.querySelector('#speech .gnote'); if (g) g.textContent = ar ? 'يحتاج Soniox إلى الإنترنت. وإذا توقف عن الاستجابة، يتولى نموذج هذا الكمبيوتر الاستماع.' : 'Soniox needs the internet. If it stops answering, the model on this PC takes over.';
                }""")
            for a in s.get("old", []):
                if isinstance(a, (int, float)):
                    pg.wait_for_timeout(a)
                elif a.startswith("hover "):
                    pg.hover(a[6:])
                    bb = pg.locator(a[6:]).first.bounding_box()
                    s["point"] = [bb["x"] + bb["width"] / 2, bb["y"] + bb["height"] / 2]
                    pg.wait_for_timeout(250)
                elif a == "away":
                    pg.mouse.move(3, 3)
                elif a.startswith("click "):
                    pg.click(a[6:])
                elif a.startswith("type "):
                    pg.keyboard.type(a[5:])
                elif a.startswith("press "):
                    pg.keyboard.press(a[6:])
                else:
                    pg.evaluate(a)
            if os.environ.get("LOOK_TRIM"):
                pg.evaluate(WTRIM)
            pg.wait_for_timeout(s.get("wait", 350))
            pg.screenshot(path=os.path.join(OUT, s["name"] + ".png"), animations="disabled" if s.get("still", True) else "allow")
            json.dump(pg.evaluate(LEAVES), open(os.path.join(OUT, s["name"] + ".json"), "w", encoding="utf-8"), ensure_ascii=False)
            print("old", s["name"], flush=True)
            cx.close()
        if b:
            b.close()
    if any("point" in s for s in shots):
        json.dump(shots, open(SHOTS, "w", encoding="utf-8"), indent=1)


main()
