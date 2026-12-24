"""Fills this worker's data folder with content for both consoles: a playlist, the video database, pictures."""
import json, os, random, sys, shutil
from PIL import Image, ImageDraw, ImageFilter
D = sys.argv[1] if len(sys.argv) > 1 else "target/look/data"
os.makedirs(D + "/images", exist_ok=True)
s = json.load(open("data/songs.json", encoding="utf-8"))
vids = []
for x in s["sources"]:
    for v in x.get("videos", []):
        vids.append((v[0], v[1]) if isinstance(v, list) else (v["id"], v["title"]))
print(len(vids), [x.get("title") for x in s["sources"]])
random.seed(4)
pick = random.sample(vids, 23)
def dur(i): return f"{2 + i % 5}:{(i * 17) % 60:02d}"
pl = [{"id": "PLsunday", "url": "https://www.youtube.com/playlist?list=PLsunday", "title": "ترانيم الأحد", "fetchedAt": 1766300000000,
       "videos": [{"id": i, "title": t, "duration": dur(n), "channel": "كنيسة الرجاء"} for n, (i, t) in enumerate(pick[:15])]},
      {"id": "PLyouth", "url": "https://www.youtube.com/playlist?list=PLyouth", "title": "Youth meeting", "fetchedAt": 1766300000000,
       "videos": [{"id": i, "title": t, "duration": dur(n + 3), "channel": "Taraoke.j"} for n, (i, t) in enumerate(pick[15:])]}]
json.dump({"playlists": pl}, open(D + "/videos.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
shutil.copy("data/songs.json", D + "/songs.json")
def grad(w, h, a, b, f):
    im = Image.new("RGB", (w, h)); px = im.load()
    for y in range(h):
        for x in range(w):
            k = f(x / w, y / h); k = min(max(k, 0), 1)
            px[x, y] = tuple(int(a[i] + (b[i] - a[i]) * k) for i in range(3))
    return im
def sun(name, w, h, sky, ground, at):
    im = grad(w, h, sky[0], sky[1], lambda x, y: y * 1.3)
    d = ImageDraw.Draw(im)
    r = h // 7; d.ellipse((at[0] * w - r, at[1] * h - r, at[0] * w + r, at[1] * h + r), fill=(255, 236, 190))
    d.polygon([(0, h), (0, h * .72), (w * .3, h * .58), (w * .62, h * .74), (w, h * .6), (w, h)], fill=ground)
    im.filter(ImageFilter.GaussianBlur(1.2)).save(f"{D}/images/{name}", quality=88)
sun("Easter sunrise.jpg", 1600, 1000, ((52, 44, 92), (246, 160, 92)), (38, 44, 40), (.5, .55))
sun("Nile at evening.jpg", 1280, 720, ((24, 60, 96), (228, 128, 96)), (22, 34, 44), (.7, .5))
def words(name, w, h, bg, lines):
    im = Image.new("RGB", (w, h), bg); d = ImageDraw.Draw(im)
    from PIL import ImageFont
    for i, (t, s0) in enumerate(lines):
        f = ImageFont.truetype("C:/Windows/Fonts/segoeuib.ttf", s0); b = d.textbbox((0, 0), t, font=f)
        d.text(((w - b[2]) / 2, h * (.32 + i * .22)), t, font=f, fill=(245, 240, 228))
    im.save(f"{D}/images/{name}")
words("Welcome slide.png", 1920, 1080, (34, 48, 78), [("Welcome", 190), ("Hope Arabic Church", 84)])
words("Offering.png", 1280, 720, (70, 40, 34), [("Offering", 130), ("Thank you for giving", 54)])
words("Prayer requests.png", 900, 1200, (30, 62, 54), [("Prayer", 150), ("requests", 150)])
words("A long file name for a picture of the youth night in December.png", 1280, 720, (58, 34, 78), [("Youth night", 120), ("Friday 7:00 PM", 60)])
print(os.listdir(D + "/images"))
