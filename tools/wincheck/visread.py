import json, sys, glob
n = sys.argv[1]
j = json.load(open(f"target/vis/vis-check-{n}/windows.json", encoding="utf-8"))
for k in ("graphics", "displayWindow", "keptFromKeyboard"):
    print(k, "=", json.dumps(j.get(k), ensure_ascii=True)[:200])
for e in j.get("timeline") or []:
    s = json.dumps(e, ensure_ascii=True)
    if any(w in s for w in ("WM_DISPLAYCHANGE", "gone", "is back", "FullScreen", "composed", "display window was opened", "focus display")):
        print("  ", s[:150])
for s in j.get("screens") or []:
    print("screen", s.get("number"), s.get("label", "").encode("ascii", "replace").decode(), s.get("bounds"), "console" if s.get("console") else "", "display" if s.get("display") else "")
for w in j.get("windows") or []:
    if w.get("round") == "windows" or True:
        r = w.get("rect") or {}
        print("window", w.get("round"), w.get("window"), [r.get("x"), r.get("y"), r.get("width"), r.get("height")], "max" if w.get("maximized") else "", "full" if w.get("fullScreen") else "", "blank!" if (w.get("picture") or {}).get("blank") else "")
