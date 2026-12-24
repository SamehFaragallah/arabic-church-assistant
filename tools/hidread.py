# what a hidden self-check saw: python tools/hidread.py <name>   (from the workspace folder; BUILD=<folder> as for hidrun.sh)
import json,glob,sys,os
n=sys.argv[1]; b=os.environ.get('BUILD','target/rel')
d=json.load(open(f'{b}/hid-{n}/windows.json',encoding='utf-8'))
for k in ('how','seconds','quit','steps','notes','graphics','displayWindow','keptFromKeyboard','console'):
    print(k, json.dumps(d.get(k), ensure_ascii=True))
for w in d['windows']:
    p=w.get('picture') or {}
    print(' ', w['round'], w['window'], w['rect'], 'full' if w['fullScreen'] else '', 'max' if w['maximized'] else '', p.get('file'), p.get('size'), 'BLANK' if p.get('blank') else '', w.get('difference'))
print('timeline:', ' | '.join(t for t in d['timeline'] if 'focus' not in t)[:1500])
print('focus changes:', sum(1 for t in d['timeline'] if 'focus' in t))
for f in glob.glob(f'{b}/hid-{n}/outside/snap-*.json'):
    s=json.load(open(f,encoding='utf-8'))
    for w in (s if isinstance(s,list) else s.get('windows',[])):
        if w.get('visible') and w.get('title'): print('  outside:', w['title'].encode('ascii','replace').decode(), w['rect'])
