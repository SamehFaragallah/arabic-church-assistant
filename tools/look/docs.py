"""docs/look: the old console on the left, the new one on the right, from the pairs s1 … s5 took (small: 256 colours)"""
import sys; sys.path.insert(0, "tools/look")
from old import *
from small import small
OUT = "docs/look"; os.makedirs(OUT, exist_ok=True)
BACK = (52, 54, 60)
def two(name, crop=None, z=1.0): return Image.open(pair(name, crop, z, 10)).convert("RGB").copy()
def under(ims, gap=12):
    im = Image.new("RGB", (max(i.width for i in ims), sum(i.height for i in ims) + gap * (len(ims) - 1)), BACK); y = 0
    for i in ims: im.paste(i, (0, y)); y += i.height + gap
    return im
def beside(ims, gap=14):
    im = Image.new("RGB", (sum(i.width for i in ims) + gap * (len(ims) - 1), max(i.height for i in ims)), BACK); x = 0
    for i in ims: im.paste(i, (x, 0)); x += i.width + gap
    return im
ONLY = sys.argv[1] if len(sys.argv) > 1 else ""
def save(name, im):
    if ONLY not in name: return
    p = f"{OUT}/{name}.png"
    small(im).save(p, optimize=True); print(name, im.size, os.path.getsize(p) // 1024, "KB")
F, Z = (0, 0, 1536, 821), 0.66
COL = (1130, 48, 406, 773)
for l in ("en", "ar"):
    save(f"1-live-{l}", under([two(f"live-{l}", F, Z), two(f"empty-{l}", F, Z)]))
    menus = {"en": ((385, 0, 380, 320), (478, 0, 380, 530), (1100, 0, 436, 530)), "ar": ((365, 0, 380, 320), (455, 0, 380, 530), (1100, 0, 436, 530))}[l]
    save(f"2-menus-{l}", beside([two(f"menu-input-{l}", menus[0], 0.8), two(f"menu-auto-{l}", menus[1], 0.8), two(f"menu-display-{l}", menus[2], 0.8)]))
    save(f"3-on-screen-{l}", under([beside([two(f"{n}-{l}", COL, 0.72) for n in a]) for a in (("video", "song", "message"), ("links", "viewer", "hold"))]))
    save(f"4-bible-{l}", under([two(f"bible-typed-{l}", (0, 48, 1536, 380), Z), two(f"bible-chapters-{l}", (0, 48, 1536, 380), Z), two(f"bible-verses-{l}", (0, 48, 1536, 560), Z)]))
    save(f"5-lyrics-{l}", two(f"lyrics-{l}", F, Z))
    save(f"6-videos-{l}", under([two(f"videos-yt-{l}", F, Z), two(f"videos-open-{l}", (0, 48, 1536, 420), Z)]))
    save(f"7-images-{l}", under([two(f"images-part-{l}", F, Z), two(f"images-whole-{l}", (0, 48, 1536, 773), Z)]))
    save(f"8-plan-history-{l}", under([two(f"plan-{l}", (0, 48, 1536, 500), Z), two(f"history-all-{l}", (0, 48, 1536, 773), Z)]))
    save(f"9-searches-{l}", under([two(f"search-{l}", (0, 0, 1536, 640), Z), two(f"find-{l}", (0, 0, 1536, 600), Z)]))
    line = lambda n, h: two(f"{n}-{l}", (0, 0, 1536, h), Z)
    save(f"10-questions-banners-cards-{l}", under([line("listening", 240), line("banner-error", 120), line("banner-silent", 120), line("hold", 120), line("testbar", 120),
        beside([two(f"quit-{l}", (478, 290, 580, 220), 0.8), two(f"quit-listening-{l}", (478, 290, 580, 220), 0.8)]), beside([two(f"peeks-{l}", (1070, 330, 466, 491), 0.72), two(f"dl-{l}", (1070, 560, 466, 261), 0.72)])]))
h = [Image.open(f"{PICS}/{n}.png").convert("RGB") for n in ("hover1", "hover2")]
save("11-mouse-over-en", under(h))
# (the banner for YouTube's sign-in is new: the page had no such button)
s = [Image.open(f"{PICS}/signin-{l}-new.png").convert("RGB").crop((0, 0, 1920, 260)).resize((1536, 208), Image.LANCZOS) for l in ("en", "ar")]
save("12-youtube-sign-in", under(s))
