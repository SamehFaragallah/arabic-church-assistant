# The website's screens

The pictures of the app on the website (`docs/`) are not pictures: they are the app's own screens copied as HTML, so search engines read their words. These scripts make them.

1. Start a test copy of the app with its own data folder, on port 5079 (never the copy the church uses):
   `VF_DATA_DIR=<test folder> PORT=5079 node server.js`. The test folder needs `lyrics.json` (song 345 is used) and the downloaded fonts in `fonts/`.
2. Take the parts, in English, in Arabic, and the projector screens:
   ```
   node tools/website/capture.js <out> en
   node tools/website/capture.js <out> ar
   node tools/website/capture.js <out> ar projector <test folder>
   ```
3. Put them in the pages: `node tools/website/build-mock.js <out> <test folder> docs`.
   This writes `docs/mock.css`, copies the app's fonts to `docs/fonts/app/`, and replaces each part in `docs/index.html` and `docs/en/index.html` between `<!--mock:NAME-->` and `<!--/mock-->`.

`grab-page.js` runs inside the app's page: for each element it keeps the styles the app's stylesheets set, as the browser worked them out, and leaves out what the browser would do anyway. The English Bible is set to the KJV, so no API.Bible text goes on the web. `capture.js` stops if a part holds the phone PIN or the tunnel's address. Run them again whenever the app's look changes.
