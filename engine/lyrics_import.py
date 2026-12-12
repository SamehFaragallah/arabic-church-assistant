"""Song lyrics for Arabic Church Assistant: reads a Tasbe7na song database (.sqlite, opened read-only) and writes the
words of its songs as JSON (data\\lyrics.json), a slide at a time, the way the database divides them. Nothing else is
taken from it (its Bible chapters are left out: the app has its own Bible).
    usage: python lyrics_import.py <database.sqlite> <lyrics.json>
Only its songs in Arabic are taken.
The JSON: {"format": 4, "source", "imported" (ms), "count", "songs": [[id, title, author, [[kind, [[line, ...], ...]], ...]]],
"passes": {song id: [[slide number in the song, [times in a row it was sung, each time it came, ...]], ...]}}
Each song's parts, slides and lines are in the database's own order (their ids). A part's kind is Tasbe7na's: 0 verse,
1 chorus, 2 bridge, 3 translation, 4 other, null when the song does not say. A line sung more than once ends with " ×N"
(N times). (Format 1 had only 1 for the chorus and 0 for everything else.)"""
import json
import os
import pathlib
import sqlite3
import sys
import time


def main(src, out):
    db = sqlite3.connect(pathlib.Path(src).resolve().as_uri() + "?mode=ro", uri=True)
    tables = {r[0] for r in db.execute("select name from sqlite_master where type='table'")}
    if not {"songs", "verses", "slides", "segments"} <= tables:
        raise SystemExit("This is not a Tasbe7na song database: it has no songs, verses, slides and segments.")
    authors = {}
    if {"song_authors", "authors"} <= tables:
        for song, name in db.execute("select sa.song, a.ar_name from song_authors sa join authors a on a.id = sa.author"):
            if name and name != "مجهول":
                authors.setdefault(song, name)
    # a stretch of lines sung more than once: its last line says how many times
    repeat = {}
    if "repetitions" in tables:
        for end, times in db.execute("select end_segment, repetitions from repetitions"):
            repeat[end] = max(times, repeat.get(end, 0))
    lines = {}
    for seg, slide, content in db.execute("select id, slide, content from segments order by id"):
        text = " ".join(str(content or "").split())
        if text:
            lines.setdefault(slide, []).append(text + (f" ×{repeat[seg]}" if repeat.get(seg, 0) > 1 else ""))
    slides, slide_ids = {}, {}
    for slide, verse in db.execute("select id, verse from slides order by id"):
        if slide in lines:
            slides.setdefault(verse, []).append(lines[slide])
            slide_ids.setdefault(verse, []).append(slide)
    verses, item_slides = {}, {}
    for verse, item, kind in db.execute("select id, item_id, type from verses order by id"):
        if verse in slides:
            verses.setdefault(item, []).append([kind if kind in (0, 1, 2, 3, 4) else None, slides[verse]])
            item_slides.setdefault(item, []).extend(slide_ids[verse])
    # how many times in a row each slide is sung, each time it comes (the table aca_slide_passes, added to data\songs.db on
    # 11 Dec 2026 from 372 YouTube performances of 223 songs): by the song, the slide's number in it (counted over its
    # parts, as here) and the times ("2,2,1"), for the console's song follower (VE.SongClock.patterns)
    sung = {}
    if "aca_slide_passes" in tables:
        for slide, passes in db.execute("select slide, passes from aca_slide_passes"):
            sung[slide] = [int(x) for x in str(passes).split(",") if x.strip().isdigit()]
    # Arabic songs only (Tasbe7na has a few in English, Turkish and Kurmanji): a newer copy of their file added in the
    # Lyrics view is taken as data\songs.db is (its Bible and other languages were removed, 29 November 2026)
    arabic = None
    if "languages" in tables and "language" in {r[1] for r in db.execute("pragma table_info(songs)")}:
        row = db.execute("select id from languages where en_name = 'Arabic'").fetchone()
        arabic = row[0] if row else None
    songs, passes = [], {}
    lang_col = "language" if arabic is not None else "null"
    for sid, item, title, lang in db.execute(f"select id, item_id, title, {lang_col} from songs order by id"):
        if item in verses and (arabic is None or lang == arabic):
            songs.append([sid, " ".join(str(title).split()), authors.get(sid, ""), verses[item]])
            got = [[k, sung[s]] for k, s in enumerate(item_slides.get(item, [])) if sung.get(s)]
            if got:
                passes[str(sid)] = got
    if not songs:
        raise SystemExit("No songs with words were found in that database.")
    data = {"format": FORMAT, "source": os.path.basename(src), "imported": int(time.time() * 1000), "count": len(songs), "songs": songs,
            "passes": passes}
    tmp = out + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, separators=(",", ":"))
    os.replace(tmp, out)
    print(json.dumps({"ok": True, "format": FORMAT, "count": len(songs), "patterns": len(passes), "bytes": os.path.getsize(out)}))


FORMAT = 4          # (4: and each song's slides sung more than once, "passes"; 3: Arabic songs only; 2: Tasbe7na's kinds of
                    #  parts; 1: chorus or not)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    try:
        main(sys.argv[1], sys.argv[2])
    except sqlite3.DatabaseError as e:
        raise SystemExit(f"That file could not be read as a song database: {e}")
