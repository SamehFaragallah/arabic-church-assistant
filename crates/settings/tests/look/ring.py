"""when does the old page show the ring (:focus-visible) on its main button: real clicks and the real 3 s wait, both languages"""
import sys, json
sys.stdout.reconfigure(encoding='utf-8')
from playwright.sync_api import sync_playwright
B='http://127.0.0.1:5381'
def state(pg):
    return pg.evaluate("""() => { const a=document.activeElement; const g=document.querySelector('.wc-go');
      return {active: a ? (a.className||a.tagName).toString().slice(0,30)+' '+(a.dataset&&a.dataset.l||'') : null, vis: a ? a.matches(':focus-visible') : null, go: g ? g.matches(':focus-visible') : null, goDisabled: g ? g.disabled : null,
      title: (document.querySelector('#wcTitle')||{}).textContent}; }""")
with sync_playwright() as p:
    b=p.chromium.launch(headless=True,args=["--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1","--force-device-scale-factor=1.5"])
    print(b.version)
    for ui in ('en','ar'):
      for replay in (True, False):
        for lang in ('en','ar'):
            pg=b.new_page(); pg.goto(B+'/index.html'); pg.wait_for_timeout(600)
            pg.evaluate("(l)=>{ if(l==='ar'&&window.I18N) window.I18N.use('ar'); }", ui)
            pg.evaluate("(r)=>ACAWelcome.show({replay:r, save: async () => {}, speech: () => null, write(){}})", replay)
            print('--- page in',ui,'replay' if replay else 'first','pick',lang); print('  open ',state(pg))
            pg.click(f'[data-l={lang}]')
            if not replay: print('  wait ',state(pg)); pg.wait_for_timeout(3300)
            print('  what ',state(pg))
            pg.click('.wc-go')
            if not replay: pg.wait_for_timeout(3300)
            print('  srch ',state(pg)); 
            if replay:
                for _ in range(3): pg.click('.wc-go')
                print('  help ',state(pg)); pg.click('[data-guide]'); print('  sx1  ',state(pg)); pg.click('[data-next]'); print('  sx2  ',state(pg)); pg.click('[data-k="4"]'); print('  sx5  ',state(pg)); pg.click('[data-back]'); print('  sx4  ',state(pg))
            pg.close()
    b.close()
