# The program's logo (the user's own picture, 24 Dec 2026): a gold screen on its stand, and the cross cut out of it, whose foot is the
# stand. Drawn from numbers in 1024ths of the picture's side; up to 64 pixels every edge stands on a whole pixel and no line is thinner
# than one.   python tools/logo.py   writes every file of it the program, the Mac app, the phone pages and the website use (Pillow, numpy)
import io, os, struct
import numpy as np
from PIL import Image, ImageChops, ImageDraw
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# half widths from the middle, and heights; LINE is the cross's border outside the screen
UP, LINE, SCREEN, ARMS, FOOT, TOP, SCREEN_Y, ARMS_Y, FOOT_Y, ROUND = 34, 9, 464, 190, 151, 200, (304, 668), (394, 461), (804, 826), (24, 3)
SIZES = (16, 20, 24, 30, 32, 36, 40, 48, 64, 256)   # what Windows asks for from 100 to 200 %

def parts(size):
    """rectangles in this size's pixels: (gold, dark), each (x0, y0, x1, y1, round corner)"""
    k, whole, w = size / 1024, size <= 64, size / 2; r = (lambda v, least=1: max(least, round(v * k))) if whole else (lambda v, least=0: v * k)
    up, b, sc, ar, fo = r(UP), r(LINE), r(SCREEN), r(ARMS), r(FOOT); t, s0, s1, a0, a1, f0, f1 = (r(v, 0) for v in (TOP, *SCREEN_Y, *ARMS_Y, *FOOT_Y))
    if whole: f1, a1, fo, s1 = max(f1, f0 + 1), max(a1, a0 + (1 if size < 24 else 2)), max(fo, up + b + 1), min(s1, f0 - 1)
    q = lambda v: v * k
    gold = [(w - up - b, t, w + up + b, (f0 + f1) / 2, q(ROUND[1])), (w - sc, s0, w + sc, s1, q(ROUND[0])), (w - fo, f0, w + fo, f1, q(ROUND[1]))]
    return gold, [(w - up, t + b, w + up, f0, 0), (w - ar, a0, w + ar, a1, 0)]
def mask(n, size):
    m = Image.new('L', (n, n), 0); d = ImageDraw.Draw(m); k = n / size
    for kind, fill in zip(parts(size), (255, 0)):
        for x0, y0, x1, y1, q in kind: d.rounded_rectangle([x0 * k, y0 * k, x1 * k - 1, y1 * k - 1], radius=q * k, fill=fill)
    return m
def gold(n, small):
    y, x = np.mgrid[0:n, 0:n] / n; t = np.clip(.62 * x + .38 * y, 0, 1)[..., None]; glow = np.exp(-(((x - .30) / .30) ** 2 + ((y - .32) / .24) ** 2))[..., None]
    a, b, c = np.array([240, 208, 138.]), np.array([217, 178, 106.]), np.array([196, 154, 86.] if small else [176, 134, 68.])   # (small: less shade)
    z = np.where(t < .5, a + (b - a) * (t / .5), b + (c - b) * ((t - .5) / .5)); return Image.fromarray(np.clip(z + (np.array([255, 241, 204.]) - z) * glow * .62, 0, 255).astype('uint8'), 'RGB')
def dark(n):
    y, x = np.mgrid[0:n, 0:n] / n; t = ((x + y) / 2)[..., None]; return Image.fromarray((np.array([31, 33, 41.]) * (1 - t) + np.array([8, 8, 10.]) * t).astype('uint8'), 'RGB')
def icon(size):
    """on its dark square, which fills the picture"""
    n = size * max(2, min(16, 2048 // size)); m, g, bg = mask(n, size), gold(n, size <= 64), dark(n)
    if size > 64:   # the edges: light from above, as on metal
        e = max(1, round(n * 3 / 1024)); up, down = ImageChops.subtract(m, ImageChops.offset(m, 0, e)), ImageChops.subtract(m, ImageChops.offset(m, 0, -e))
        g = Image.composite(Image.new('RGB', g.size, (255, 246, 216)), g, up.point(lambda v: v * 6 // 10)); g = Image.composite(Image.new('RGB', g.size, (120, 86, 34)), g, down.point(lambda v: v * 5 // 10))
    bg.paste(g, (0, 0), m); q = Image.new('L', (n, n), 0); ImageDraw.Draw(q).rounded_rectangle([0, 0, n - 1, n - 1], radius=round(n * 220 / 1024), fill=255); out = bg.convert('RGBA'); out.putalpha(q)
    return out.resize((size, size), Image.BOX if size <= 64 else Image.LANCZOS)
def mac(size):
    """as Apple's icons stand: 824 of 1024, with room around (small: a little more of it, for whole pixels)"""
    w = {16: 14, 32: 28, 64: 52}.get(size) or round(size * 824 / 2048) * 2; c = Image.new('RGBA', (size, size), (0, 0, 0, 0)); c.paste(icon(w), ((size - w) // 2,) * 2); return c
def ico(sizes):
    pics = []
    for s in sizes: b = io.BytesIO(); icon(s).save(b, 'PNG', optimize=True); pics.append(b.getvalue())
    at = 6 + 16 * len(pics); head = struct.pack('<HHH', 0, 1, len(pics))
    for s, p in zip(sizes, pics): head += struct.pack('<BBBBHHII', s % 256, s % 256, 0, 0, 1, 32, len(p), at); at += len(p)
    return head + b''.join(pics)
def svg(grid=None):
    """for the program's own pages and the website; `grid`: on so many whole pixels (small: drawn at 24, 36, 48 ...)"""
    n = grid or 1024; g, h = parts(n if grid else 1024); f = lambda v: ('%.2f' % v).rstrip('0').rstrip('.')
    rects = lambda L: ''.join('<rect x="%s" y="%s" width="%s" height="%s"%s/>' % (f(x0), f(y0), f(x1 - x0), f(y1 - y0), ' rx="%s"' % f(q) if q >= .3 else '') for x0, y0, x1, y1, q in L)
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 %d %d"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2=".6"><stop offset="0" stop-color="#f3d897"/><stop offset=".5" stop-color="#d9b26a"/>'
            '<stop offset="1" stop-color="#b98f4b"/></linearGradient><linearGradient id="d" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1f2129"/><stop offset="1" stop-color="#08080a"/></linearGradient></defs>'
            '<rect width="%d" height="%d" rx="%s" fill="url(#d)"/><g fill="url(#g)">%s</g><g fill="#131419">%s</g></svg>\n') % (n, n, n, n, f(n * 220 / 1024), rects(g), rects(h))

if __name__ == '__main__':
    def put(path, data):
        p = os.path.join(ROOT, *path.split('/')); os.makedirs(os.path.dirname(p), exist_ok=True)
        if isinstance(data, Image.Image): b = io.BytesIO(); data.save(b, 'PNG', optimize=True); data = b.getvalue()
        open(p, 'wb').write(data if isinstance(data, bytes) else data.encode()); print('%8d bytes  %s' % (os.path.getsize(p), path))
    one, many = icon(256), ico(SIZES)
    for f in ('assets/icon.png', 'crates/shell/assets/icon.png', 'docs/img/icon.png'): put(f, one)
    for f in ('assets/icon.ico', 'crates/shell/assets/icon.ico'): put(f, many)
    for s in (16, 32, 64): put('assets/icon-mac-%d.png' % s, mac(s))   # (scaled down by the Mac, their fine lines went soft)
    put('assets/icon-mac.png', mac(1024)); put('assets/logo.svg', svg()); put('crates/ui/assets/logo-small.svg', svg(24)); put('docs/img/logo-small.svg', svg(24))
