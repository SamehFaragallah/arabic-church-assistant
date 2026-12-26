# Libraries with a change of our own

`iced_graphics` 0.14.0 (iced, MIT license, https://github.com/iced-rs/iced): one rule changed, in `src/text.rs`,
`impl PartialEq for Raw`. Two raw texts are the same when they are the same buffer at the same place in the same colour;
the original said they never are. It matters only when the windows are drawn by the processor (iced_tiny_skia compares
each frame with the last one and draws what changed): every `Para` (crates/ui/src/para.rs) is a raw text, so the whole
window was drawn again for a moving level meter. The graphics-card way does not compare texts. And (23 Dec 2026)
`Text::visible_bounds`: a raw text's place with its transformation, as the other kinds of text: in a list that was scrolled,
a text that changed was drawn again where it would stand unscrolled, and the old words stayed under the new ones.

`iced_tiny_skia` 0.14.1 (iced's drawing on the processor, MIT license):
- `src/raster.rs`, `Pipeline::draw`: a picture is put exactly where it belongs. The original rounded its place to the
  picture's own pixels, so an enlarged picture (the QR code: about 30 pixels made 700 wide) stood up to one enlarged pixel
  off.
- `src/window/compositor.rs`, `present`: only what was drawn again is put on the window (`present_with_damage`), nothing
  when nothing changed. The original copied the whole window each time (31 MB for a 4K one).
- `src/engine.rs`, `draw_text`, and `src/text.rs` (`Crop`, `blit`): every text is cut at its own edge as well as at its
  layer's, point for point, without a mask (23 Dec 2026). The original did not look at a raw text's own edge at all, and every
  text of ours is one (`Para`): on the user's laptop the set prayers in Settings ran out of their boxes, the engine's line
  over its buttons, and bits of their letters stayed as white dots over the tabs on the left. (It is also quicker: a letter is
  put on the window by a plain loop, and no mask as large as the window is made for a text at an edge. The narrowed mask of
  22 Dec, "/" and "Fold all" gone beside a search box, went with it.)
- `src/quad.rs` (new), `draw_quad` in `src/engine.rs`: a box's ground, outline and round corners are put on the window point
  by point, as the graphics card's shader has them (23 Dec 2026). The original filled and stroked a path for each, through a
  picture and a mask of its own when a corner is rounder than the outline is thick: one step of the wheel in Settings took
  81 ms to draw on this PC (a laptop: a third of a second), now 5.
- `src/engine.rs`, `draw_image`, `src/raster.rs`, `src/vector.rs`: a picture is cut at its own edge, its corners rounded, all
  on whole points, as on the graphics card; an icon is cut like a letter (23 Dec 2026). The original drew all of a picture that
  covers its box, square: videos' pictures in cards.
- `src/engine.rs`, `draw_shadow`: a box's shadow is drawn only in the part being drawn again. The original drew all of it
  each time, over everything: with a countdown on its button the welcome's page went black, a little more each second (at
  200 %, 22 Dec 2026). And `src/layer.rs`: a box's part to draw again reaches as far as its shadow.
- `src/raster.rs`, `blit` (new), used by `draw_image` in `src/engine.rs`: a picture that is not turned, rounded or see-through
  (nearly every one) is put on the window by a loop of our own, a large one by up to four of the processor's cores at once (24 Dec
  2026: a picture moved live on the projector). The same points as tiny-skia's (at most 1 of 255 apart), in a quarter of the
  time: a 12-megapixel photograph on a 1080p screen took 21 to 25 ms a frame on this PC, now 5. Test: `crates/ui/tests/processor.rs`,
  `a_picture_the_quick_way_is_the_same_picture`.
- the same `present`: at another scaling everything is drawn again. The original compared the layers of two scalings, in
  logical pixels, and words went missing after a window came to another screen or the console's zoom changed.

**Light letters** (22 Dec 2026): a browser makes the points a light letter covers in part brighter (its text gamma), iced
does not: beside the old page the same white and grey words looked thin and dim (15 to 22 % less light at 150 %). Now, for a
letter whose colour is light, a point covered `c` is drawn as `c + 0.8 c (1 - c)` (0.8: between what matched at 125 % and at 150 %); dark letters are as they were. In two places, the
same rule in both: `cryoglyph` 0.1.0 (the letters on the graphics card, MIT / Apache-2.0 / zlib), `src/shader.wgsl`; and
`iced_tiny_skia`, `src/text.rs` (`lightness`, `covers`).

**The memory for letters** (26 Dec 2026, the user: "when text size goes above 140 % it starts showing weird stuff on the main
projector"): the letters' bodies were right, and in the places of their dots and of the reference stood bits of the console's
words. All windows share one memory for letters on the graphics card (`cryoglyph`, `src/text_atlas.rs`); letters stand in it in
rows, a row keeps its height, and small letters take every free row in time, so a letter larger than any before it found no
room; iced then drew the frame from the places of an earlier one, which were other letters' by then. Now nothing of an earlier
frame is ever drawn; when there is no room the memory is emptied and the frame's texts are prepared again (`iced_wgpu`,
`src/text.rs`, `prepare_again`, and `src/lib.rs`), and it grows past 1024 points only when that did not help within 10 seconds
(so it also stays small: over a service it went to 8192, 64 MB). Test: `crates/shell/tests/letters.rs`.

**Heavier letters** (26 Dec 2026, Settings → Display → Boldness): where both ways of drawing asked cosmic-text for a letter's
picture they ask `crates/heavy` (`aca_heavy::image`): the same picture, with a line around the letter when its flags say so
(`cryoglyph`, `src/text_render.rs`; `iced_tiny_skia`, `src/text.rs`).

**Typing in Arabic** (23 Dec 2026, the user: "the selected location bar that is showing where the next letter will be is
coming behind the letter"): iced takes every line for one that runs to the right. `iced_graphics`, `src/text/bidi.rs` (new):
where each letter of a line stands and which way it runs, so where the caret is after it and what a selection covers, in
Arabic, English and both; used by the many-line editor (`src/text/editor.rs`, `selection`, and the arrow keys over a
selection) and by `iced_widget` 0.14.2 (iced, MIT; the only file changed is `src/text_input.rs`, and a line in
`src/pick_list.rs` that newer Rust warns of): the caret after the last letter, the selection seen, the arrow keys the way they
point, a press beside the words, a long Arabic line moved so that its caret (typing) or its beginning (else) is seen.
Tests: `crates/ui/tests/typing.rs`.

When iced is updated: take the new versions, make the same changes, or drop them if iced has them.

**Outlines and thin lines** (22 Dec 2026, "make sure this sizes well and works on all scaling options"): at 125, 150 or
175 % a line of 1 px was drawn 1.25, 1.5 or 1.75 points thick: soft, and heavier than the old page's (a browser rounds an
outline down to whole points, never under one). The same rule in both ways of drawing: `iced_wgpu` 0.14.0 (iced, MIT),
`src/shader/quad.wgsl` (`whole`, `snapped`), `quad/solid.wgsl`, `quad/gradient.wgsl`; and `iced_tiny_skia`, `src/engine.rs`
(`on_points`), which now also puts every box on whole points, as the graphics-card way always did. A box of 1 px or less is
a line: always that thick, never one point here and two there.

**Icons** (22 Dec 2026): an SVG is painted at exactly the points it is shown in. The original painted it at its size rounded
up (graphics card) or cut down (processor), while its edges are put on whole points: at 125 or 150 %, and at the console's
zoom in a small window, an icon lost its middle row, or stood a point off. `iced_wgpu`, `src/image/mod.rs` and
`src/image/vector.rs`; `iced_tiny_skia`, `src/vector.rs`. Neither reads the system's fonts for it any more (the icons hold
no words).

**A trap in building** (22 Dec 2026): never build a copy of this workspace into the same target folder. A copy at
`target/rel/stage1` was, and from then on cargo took the copy's old parts for the new ones ("Fresh": their lists of files
named the copy's files, which never changed): two builds held old speech and video code though every test passed. When a
change does not show up: `cargo clean -p <the crate> --profile <fast|ship> --target-dir target/rel`, and look for a word of
the new code in the program itself. (The rule kept here before, to clean after every change in vendor/, came from the same
copy.)

**Tests of the processor's drawing**: `crates/ui/tests/common/window.rs` is a window drawn frame after frame as the
compositor does it; after each step it must be the same, point for point, as drawn from nothing (`left_behind`). Used in
`crates/ui/tests/processor.rs` and, for all of Settings scrolled through, `crates/settings/tests/processor.rs`.

`samehasr` 0.1.0 (the speech model's runtime, MIT license, https://github.com/SamehFaragallah/SamehASR, commit c4f8b05):
`src/gpu/shaders.rs`, `MM_TILE`: the two tiles in shared memory are single numbers, not vectors of four (24 Dec 2026).
Four threads wrote the four components of one vector at the same time, which WGSL does not promise to keep apart: Nvidia's,
AMD's and Intel's graphics do, Apple's write the whole vector, and the model heard nonsense on a Mac. The same words to the
letter and the same speed on an RTX 4070.
`src/models/cohere.rs`, `gpu_differs` (new): the graphics card's result beside the processor's for one short sound. The app asks
for it each time the model is loaded on a card (0.1 s) and uses the processor when they are far apart (crates/speech/src/model.rs).

`tiny_http` 0.12.0 (the app's HTTP server, MIT / Apache-2.0, https://github.com/tiny-http/tiny-http): `src/util/task_pool.rs`,
`spawn` (24 Dec 2026). A thread woken for one connection still counted as free until it was up; a second connection that came
in that moment was put in the queue for it too, and had no thread until some other connection ended. The console's request then
had no answer, for ten minutes at most: rare on a fast PC, seen on a slow Mac. Now a new thread is made unless more threads wait
than there are connections in the queue. The test: `many_at_the_same_moment` (crates/server/tests/server.rs; without the change
it failed each time here).

And `src/util/equal_reader.rs`, `drop` (24 Dec 2026): the rest of a body that nobody read is thrown away 64 KB at a time. It was
read into a buffer as large as the client said its body was: a length no computer has the memory for ended the program. The
test: `a_body_that_only_says_it_is_large` (the same file).
