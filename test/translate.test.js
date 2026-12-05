// Run: node test/translate.test.js  — the phone's Translate: the lines on the screen translated together and cut back
// into lines (answers shaped like Google's web translator's; no internet needed)
const os = require('os'), fs = require('fs'), path = require('path');
const { createTranslator, cut } = require('../translate');
let pass = 0, fail = 0;
const eq = (n, g, w) => { const a = JSON.stringify(g), b = JSON.stringify(w); if (a === b) pass++; else { fail++; console.log('FAIL', n, '\n got ', a, '\n want', b); } };

eq('cut: the numbered pieces', cut('[1] You promised [2] You would give me another reality [3] You promised', 3), ['You promised', 'You would give me another reality', 'You promised']);
eq('cut: a number missing, or out of order: null', [cut('[1] a [3] b', 2), cut('[2] a [1] b', 2), cut('Before it [1] b [2] c', 2)], [null, null, null]);
eq('cut: «【2】» and a zero-width space kept by the translator', cut('[1] Praise to the Lord, exalt me ​【2】 And joy', 2), ['Praise to the Lord, exalt me', 'And joy']);

(async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'vf-tr-'));
  const asked = [];
  // Google's answer: the English in pieces ([text, source]), then how the words sound ([null, null, null, roman])
  const answer = (en, roman) => ({ ok: true, status: 200, json: async () => [[...en.map(e => [e, e]), [null, null, null, roman]]] });
  let reply = null;
  const tr = createTranslator({ dataDir: dir, fetch: async url => { asked.push(decodeURIComponent(url.split('&q=')[1])); return reply(asked[asked.length - 1]); } });
  reply = () => answer(['[1] You promised ', '[2] You would give me another reality'], "[1] 'iint waeudt [2] 'inak tadini waqie tani");
  let r = await tr.together(['إنت وعدت', 'إنَّك تديني واقع تاني'], 'en');
  eq('the screen\'s lines go together, numbered, in one request', asked, ['[1] إنت وعدت [2] إنَّك تديني واقع تاني']);
  eq('… and come back a line each, with how they sound', r.map(x => [x.text, x.en, x.roman]), [['إنت وعدت', 'You promised', "'iint wa'udt"], ['إنَّك تديني واقع تاني', 'You would give me another reality', "'inak tadini waqi' tani"]]);
  r = await tr.together(['إنت وعدت', 'إنَّك تديني واقع تاني'], 'en');
  eq('the same screen again: kept, not asked again', [asked.length, r[1].en], [1, 'You would give me another reality']);
  // the numbers not kept: each line on its own
  asked.length = 0;
  reply = q => (q.includes('[1]') ? answer(['You promised. You will make my heart'], 'x') : answer(q.split('\n').map((l, i, a) => (l === 'قلبي' ? 'My heart' : 'Elsewhere') + (i < a.length - 1 ? '\n' : '')), 'qalbi\nfi'));
  r = await tr.together(['قلبي', 'في حتة تاني'], 'en');
  eq('the numbers lost: each line on its own', [asked.length, r.map(x => x.en)], [2, ['My heart', 'Elsewhere']]);
  fs.rmSync(dir, { recursive: true, force: true });
  console.log(`${pass} passed, ${fail} failed`);
  process.exitCode = fail ? 1 : 0;
})().catch(e => { console.log('FAIL: the test stopped: ' + (e && e.stack || e)); process.exitCode = 1; });
