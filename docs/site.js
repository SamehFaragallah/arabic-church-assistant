// The download buttons: without this script they open the release pages on GitHub. With it, each one downloads the
// newest file for its computer straight away, and the version and size next to it are the real ones. (A Mac or
// offline release can be newer or older than the Windows one, so each kind is looked for in the recent releases.)
(function () {
  var ar = document.documentElement.lang === 'ar';
  function mb(bytes) { var n = Math.round(bytes / 1e6); return ar ? n.toLocaleString('ar-EG') + ' ميجا' : n + ' MB'; }
  fetch('https://api.github.com/repos/SamehFaragallah/arabic-church-assistant/releases?per_page=20', { headers: { Accept: 'application/vnd.github+json' } })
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
      wire('mac-arm', newest(/-Mac-AppleSilicon\.zip$/), true);
      wire('mac-intel', newest(/-Mac-Intel\.zip$/), true);
      wire('offline', newest(/-Windows-Offline\.zip\.001$/), false);
    })
    .catch(function () { /* GitHub did not answer: the buttons stay on the release pages */ });
})();
