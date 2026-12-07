// Run: node test/translate.test.js  — the phone's Translate: the lines on the screen translated together and cut back
// into lines (answers shaped like Google's web translator's; no internet needed)
const os = require('os'), fs = require('fs'), path = require('path');
const { createTranslator, cut, share } = require('../translate');
let pass = 0, fail = 0;
const eq = (n, g, w) => { const a = JSON.stringify(g), b = JSON.stringify(w); if (a === b) pass++; else { fail++; console.log('FAIL', n, '\n got ', a, '\n want', b); } };

eq('cut: the numbered pieces', cut('[1] You promised [2] You would give me another reality [3] You promised', 3), ['You promised', 'You would give me another reality', 'You promised']);
eq('cut: a number missing, or out of order: null', [cut('[1] a [3] b', 2), cut('[2] a [1] b', 2), cut('Before it [1] b [2] c', 2)], [null, null, null]);
eq('cut: a comma put after a number goes with the line before', cut('[1] I will overcome my weakness [2], my illness, and my fear', 2), ['I will overcome my weakness', 'my illness, and my fear']);
eq('share: the numbers lost, the English shared out by the length of the lines, at a comma or before "who"', [share('By declaring my faith, I see my God who has authority', ['باعلن إيماني شايف إلهي', 'ليه السلطان']), share('I will overcome my weakness, my illness and my fear with my faith', ['أنا هاغلب ضعفي', 'ومرضي وخوفي بإيماني'])], [['By declaring my faith, I see my God', 'who has authority'], ['I will overcome my weakness,', 'my illness and my fear with my faith']]);
eq('share: how the words sound, word for word', share("baelin 'iimani shayif 'iilahi lih alsultan", ['باعلن إيماني شايف إلهي', 'ليه السلطان'], true), ["baelin 'iimani shayif 'iilahi", 'lih alsultan']);
eq('cut: «【2】» and a zero-width space kept by the translator', cut('[1] Praise to the Lord, exalt me ​【2】 And joy', 2), ['Praise to the Lord, exalt me', 'And joy']);

(async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'vf-tr-'));
  const asked = [];
  // Google's answer: the English in pieces ([text, source]), then how the words sound ([null, null, null, roman])
  const answer = (en, roman) => ({ ok: true, status: 200, json: async () => [[...en.map(e => [e, e]), [null, null, null, roman]]] });
  let reply = null;
  const tr = createTranslator({ dataDir: dir, gap: 0, fetch: async url => { asked.push(decodeURIComponent(url.split('&q=')[1])); return reply(asked[asked.length - 1]); } });
  reply = () => answer(['[1] You promised ', '[2] You would give me another reality'], "[1] 'iint waeudt [2] 'inak tadini waqie tani");
  let r = await tr.together(['إنت وعدت', 'إنَّك تديني واقع تاني'], 'en');
  eq('the screen\'s lines go together, numbered, in one request', asked, ['[1] إنت وعدت [2] إنَّك تديني واقع تاني']);
  eq('… and come back a line each, with how they sound', r.map(x => [x.text, x.en, x.roman]), [['إنت وعدت', 'You promised', "'iint wa'udt"], ['إنَّك تديني واقع تاني', 'You would give me another reality', "'inak tadini waqi' tani"]]);
  r = await tr.together(['إنت وعدت', 'إنَّك تديني واقع تاني'], 'en');
  eq('the same screen again: kept, not asked again', [asked.length, r[1].en], [1, 'You would give me another reality']);
  // the numbers not kept: the passage's English shared out among the lines, not each line asked again on its own (that
  // lost the meaning: «ليه السلطان», "Why the Sultan?")
  asked.length = 0;
  reply = () => answer(['You promised. You will make my heart'], 'x');
  r = await tr.together(['قلبي', 'في حتة تاني'], 'en');
  eq('the numbers lost: one request, the English shared out', [asked.length, r.map(x => x.en)], [1, ['You promised.', 'You will make my heart']]);
  // the line before, for its meaning: sent first, not given back
  asked.length = 0;
  reply = () => answer(['[1] By declaring my faith, I see my God ', '[2] Who has the authority'], "[1] baelin 'iimani shayif 'iilahi [2] lih alsultan");
  r = await tr.together(['ليه السلطان'], 'en', { before: ['باعلن إيماني شايف إلهي'] });
  eq('the line before goes first, numbered with it', asked, ['[1] باعلن إيماني شايف إلهي [2] ليه السلطان']);
  eq('… and only the line asked for comes back', r.map(x => [x.text, x.en, x.roman]), [['ليه السلطان', 'Who has the authority', 'lih alsultan']]);

  // Google refusing ("too many requests"): left alone for a minute, then 2…; nothing asked meanwhile (5 Dec, the church
  // laptop: each refusal was asked again at once, and the phone's Live tab asked every second)
  let clock = 1e12;
  const asked2 = [], logged = [];
  let status = 429;
  const tr2 = createTranslator({ dataDir: dir, gap: 0, now: () => clock, log: m => logged.push(m),
    fetch: async url => { asked2.push(url); return status === 200 ? answer(['[1] One ', '[2] Two'], '[1] wahid [2] ithnan') : { ok: false, status, json: async () => null }; } });
  r = await tr2.together(['واحد', 'اتنين'], 'en');
  eq('refused: one request, not again for each line', asked2.length, 1);
  eq('… the lines say so, and in how long it asks again', r.map(x => [x.en, x.error, x.retryIn]), [['', 'Google Translate asked us to wait (too many requests)', 60000], ['', 'Google Translate asked us to wait (too many requests)', 60000]]);
  eq('… and the log says how many requests went before', /refused \(429\) after 1 requests in 10 minutes/.test(logged[0] || ''), true);
  clock += 30e3;
  r = await tr2.lines(['واحد'], 'en');
  eq('half a minute later: not asked, 30 s to go', [asked2.length, r[0].retryIn], [1, 30000]);
  clock += 31e3;
  r = await tr2.lines(['واحد'], 'en');
  eq('a minute later: asked again, refused again: 2 minutes', [asked2.length, r[0].retryIn], [2, 120000]);
  clock += 121e3; status = 200;
  r = await tr2.together(['واحد', 'اتنين'], 'en');
  eq('then answered', [asked2.length, r.map(x => x.en)], [3, ['One', 'Two']]);
  // Google's "unusual traffic" page in place of the answer: refused too (and the rest starts again at a minute)
  const tr3 = createTranslator({ dataDir: dir, gap: 0, now: () => clock, fetch: async () => ({ ok: true, status: 200, json: async () => { throw new SyntaxError('Unexpected token <'); } }) });
  r = await tr3.lines(['تلاتة'], 'en');
  eq('a web page in place of the answer: refused', r[0].retryIn, 60000);
  // two phones asking for the same line at once: one request
  const asked4 = [];
  const tr4 = createTranslator({ dataDir: dir, gap: 0, fetch: async url => { asked4.push(url); await new Promise(res => setTimeout(res, 30)); return answer(['Four'], 'arba3a'); } });
  const both = await Promise.all([tr4.lines(['أربعة'], 'en'), tr4.lines(['أربعة'], 'en')]);
  eq('the same line asked twice at once: one request', [asked4.length, both.map(x => x[0].en)], [1, ['Four', 'Four']]);
  fs.rmSync(dir, { recursive: true, force: true });
  console.log(`${pass} passed, ${fail} failed`);
  process.exitCode = fail ? 1 : 0;
})().catch(e => { console.log('FAIL: the test stopped: ' + (e && e.stack || e)); process.exitCode = 1; });
