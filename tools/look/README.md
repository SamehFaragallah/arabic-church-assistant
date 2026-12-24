# Old page and new console side by side

The scripts that took `docs/look/` (22 Dec 2026). They run from the workspace folder and keep their data and pictures in
`target/look/` (made again when it is gone). They need Python with Pillow and Playwright, and Edge.

1. Build: `tools/low.sh cargo build --profile fast -p aca-app -p aca-console --bins --example look --target-dir target/rel`
2. The old page's own fonts, or it is drawn in others and every comparison is wrong: copy the old app's `data\fonts` into
   `target/look/data/fonts` and `target/look/data2/fonts` after the first start.
3. `bash tools/look/server.sh start data 5360`, `bash tools/look/server.sh start data2 5362`,
   `python tools/look/proxy.py 5370 5362 &`, then `python tools/look/s1.py en 1.25` (s2 to s5: the other tabs; `BY=processor`:
   as an old laptop draws it; `sweep.py`: every state at 100 to 300 %). Pictures: `target/look/pics/<name>-old|new|pair.png`.
4. `bash tools/look/server.sh stop data 5360` (and data2 5362).
