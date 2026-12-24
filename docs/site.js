// The download buttons: without this script they open the release pages on GitHub. With it, each one downloads the
// newest file for its computer straight away, and the version and size next to it are the real ones. (A Mac or
// offline release can be newer or older than the Windows one, so each kind is looked for in the recent releases.)
(function () {
  var ar = document.documentElement.lang === 'ar';
  function mb(bytes) { var n = Math.round(bytes / 1e6); return ar ? n.toLocaleString('ar-EG') + ' ميجابايت' : n + ' MB'; }

  // On a Mac (9 Dec 2026, the user: "The website says "Download for windows" as the main middle button even on mac. Make
  // it say download for Mac"): the main download button ([data-main]) and the line under it ([data-main-fine]) are the
  // Mac's, and the download list puts the Mac's first. Its chip as the browser tells it: Chrome and Edge say; Safari does
  // not, and then an Apple chip (every Mac since 2020), with the Intel one named right under the button. (An iPad says
  // "Mac" too, but has a touch screen.)
  var mac = /Mac/.test(navigator.platform || '') && !(navigator.maxTouchPoints > 1);
  function macChip() {
    function graphics() {          // «Intel …» or «AMD Radeon …» graphics: an Intel Mac; Safari only says «Apple GPU»
      try {
        var c = document.createElement('canvas').getContext('webgl'), e = c && c.getExtension('WEBGL_debug_renderer_info');
        if (e && /Intel|AMD|Radeon/i.test(String(c.getParameter(e.UNMASKED_RENDERER_WEBGL)))) return 'intel';
      } catch (x) { /* nothing to tell from */ }
      return 'arm';
    }
    var ua = navigator.userAgentData;
    if (ua && ua.getHighEntropyValues) {
      return ua.getHighEntropyValues(['architecture']).then(function (v) {
        return v.architecture === 'x86' ? 'intel' : v.architecture === 'arm' ? 'arm' : graphics();
      }, graphics);
    }
    return Promise.resolve(graphics());
  }
  function forMac(chip) {
    var intel = chip === 'intel', kind = intel ? 'mac-intel' : 'mac-arm', other = intel ? 'mac-arm' : 'mac-intel';
    var page = 'https://github.com/SamehFaragallah/arabic-church-assistant/releases';     // (until GitHub answers)
    document.querySelectorAll('[data-main][data-dl="win"]').forEach(function (a) {
      a.setAttribute('data-dl', kind);
      a.href = page;
      for (var n = a.lastChild; n; n = n.previousSibling) {
        if (n.nodeType === 3 && n.textContent.trim()) { n.textContent = ' ' + (ar ? 'نزّل نسخة Mac' : 'Download for Mac') + ' '; break; }
      }
    });
    document.querySelectorAll('[data-os-other]').forEach(function (a) { a.textContent = ar ? 'نسخة Windows' : 'Windows version'; });
    var sep = ar ? '، ' : ' · ';
    var needs = intel ? (ar ? 'macOS 13.4 أو أحدث، معالج Intel' : 'macOS 13.4 or newer, Intel chip') : (ar ? 'macOS 14 أو أحدث، معالج Apple' : 'macOS 14 or newer, Apple chip');
    var otherName = intel ? (ar ? 'Mac بمعالج Apple؟' : 'A Mac with an Apple chip?') : (ar ? 'Mac بمعالج Intel؟' : 'A Mac with an Intel chip?');
    document.querySelectorAll('[data-main-fine]').forEach(function (p) {
      p.innerHTML = '<span data-ver="' + kind + '" data-prefix="' + (ar ? 'الإصدار ' : 'Version ') + '">' + (ar ? 'آخر إصدار' : 'Latest version') + '</span>' + sep +
        '<span data-size="' + kind + '">' + (ar ? (intel ? 'نحو ٢٦٠ ميجابايت' : 'نحو ٢٢٠ ميجابايت') : (intel ? 'about 260 MB' : 'about 220 MB')) + '</span>' + sep +
        needs + sep + (ar ? 'مجاني' : 'free') + ' · <a data-dl="' + other + '" href="' + page + '">' + otherName + '</a>';
    });
    document.querySelectorAll('.downloads .btn.primary[data-dl="win"]').forEach(function (a) { a.classList.remove('primary'); });
    document.querySelectorAll('.downloads [data-dl="' + kind + '"]').forEach(function (a) { a.classList.add('primary'); });
  }

  (mac ? macChip().then(forMac, function () { forMac('arm'); }) : Promise.resolve()).then(function () { return fetch('https://api.github.com/repos/SamehFaragallah/arabic-church-assistant/releases?per_page=20', { headers: { Accept: 'application/vnd.github+json' } }); })
    .then(function (r) { if (!r.ok) throw new Error(r.status); return r.json(); })
    .then(function (releases) {
      releases = releases.filter(function (r) { return !r.draft && !r.prerelease; });
      function newest(pattern) {
        for (var i = 0; i < releases.length; i++) {
          var files = releases[i].assets || [];
          for (var j = 0; j < files.length; j++) if (pattern.test(files[j].name)) return { release: releases[i], file: files[j] };
        }
        return null;
      }
      function wire(kind, found, direct) {
        if (!found) return;
        var version = found.release.tag_name.replace(/^v/, '').replace(/-mac$/, '');
        document.querySelectorAll('[data-dl="' + kind + '"]').forEach(function (a) {
          a.href = direct ? found.file.browser_download_url : found.release.html_url;
        });
        document.querySelectorAll('[data-size="' + kind + '"]').forEach(function (s) { s.textContent = mb(found.file.size); });
        document.querySelectorAll('[data-ver="' + kind + '"]').forEach(function (s) { s.textContent = (s.getAttribute('data-prefix') || '') + version; });
      }
      wire('win', newest(/-Windows\.zip$/), true);
      wire('mac-arm', newest(/-(Mac|macOS)-AppleSilicon\.zip$/), true);
      wire('mac-intel', newest(/-(Mac|macOS)-Intel\.zip$/), true);
      wire('offline', newest(/-Windows-Offline\.zip\.001$/), false);
    })
    .catch(function () { /* GitHub did not answer: the buttons stay on the release pages */ });
})();

// The app's own tutorial, drawn in the page (8 Dec 2026, the user: "include the tutorial in the website so users know
// what this app does"): tutorial.js is the app's welcome.js. Back and Next; its last button goes to the downloads.
(function () {
  var box = document.getElementById('tour');
  if (!box || !window.ACAWelcome) return;
  var ar = document.documentElement.lang === 'ar';
  window.ACAWelcome.show({
    into: box, lang: ar ? 'ar' : 'en', img: ar ? 'img/' : '../img/',
    lastLabel: ar ? 'نزّل البرنامج' : 'Download the app',
    done: function () { document.getElementById('download').scrollIntoView({ behavior: 'smooth' }); },
  });
})();

// The app's screens on the page (mock.css) are drawn at their real size and scaled down to fit: fitMocks() is in the page's <head>
if (window.fitMocks) { fitMocks(); addEventListener('resize', fitMocks); }
