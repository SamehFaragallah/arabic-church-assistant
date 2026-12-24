// Run first in every frame of the window that takes a sound out of a YouTube video (capture.rs); it does something only
// in the player's own frame. YouTube feeds its player the sound and the picture apart, in pieces: a copy of each piece
// of the sound goes to our page around it (web/sound.html), which gives them to the program. The picture never does.
(() => {
  // (this computer's own address: the stand-in the tests put in YouTube's place)
  if (window.top === window || !/(^|\.)youtube(-nocookie)?\.com$|^localhost$/.test(location.hostname)) return;
  // (only in our own page, and told to nobody else)
  const ours = Array.from(location.ancestorOrigins || []).pop() || '';
  if (!/^http:\/\/(localhost|127\.0\.0\.1):\d+$/.test(ours)) return;
  const tell = (m, given) => window.top.postMessage({ acaSound: m }, ours, given || []);

  // ---- the pieces
  const fed = new WeakMap();   // a sound buffer: { n, source, run }
  let n = 0;
  for (const Source of [window.MediaSource, window.ManagedMediaSource]) {
    if (!Source) continue;
    // the player is fed on this page's own thread, where this script is; and with a sound the program can keep
    try { Object.defineProperty(Source, 'canConstructInDedicatedWorker', { value: false }); } catch (e) {}
    const can = Source.isTypeSupported;
    Source.isTypeSupported = type => !(/^audio\/.*codecs/i.test(type) && !/opus|mp4a\.40\.2\b/i.test(type)) && can.call(Source, type);
    const add = Source.prototype.addSourceBuffer;
    Source.prototype.addSourceBuffer = function (type) {
      const buffer = add.apply(this, arguments);
      if (/^audio\//i.test(type)) {
        const it = { n: ++n, source: this, run: 0 };
        fed.set(buffer, it);
        buffer.addEventListener('updateend', () => {
          const have = [];
          try { for (let i = 0; i < buffer.buffered.length; i++) have.push([buffer.buffered.start(i), buffer.buffered.end(i)]); } catch (e) { return; }
          tell({ of: it.n, have, long: this.duration });
        });
      }
      return buffer;
    };
  }
  const Buffer = window.SourceBuffer && SourceBuffer.prototype;
  if (Buffer) {
    const append = Buffer.appendBuffer;
    Buffer.appendBuffer = function (data) {
      append.apply(this, arguments);   // (a full buffer throws here: the same piece comes again)
      const it = fed.get(this);
      if (!it) return;
      const piece = ArrayBuffer.isView(data) ? data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength) : data.slice(0);
      tell({ of: it.n, run: it.run, shift: this.timestampOffset, piece }, [piece]);
    };
    // (after these the next piece begins anew)
    for (const name of ['abort', 'changeType']) {
      const does = Buffer[name];
      if (does) Buffer[name] = function () { const it = fed.get(this); if (it) it.run++; return does.apply(this, arguments); };
    }
  }

  // ---- the video itself: where it is, to the hundredth of a second, and what the page asks
  let video = null, until = null, recorder = null;
  const where = () => video && tell({ at: video.currentTime, long: video.duration, paused: video.paused, ended: video.ended, wide: video.videoWidth });
  const watch = () => {
    const v = document.querySelector('video');
    if (!v || v === video) return;
    video = v;
    for (const e of ['play', 'pause', 'seeked', 'ended', 'durationchange', 'loadeddata']) v.addEventListener(e, where);
  };
  new MutationObserver(watch).observe(document, { subtree: true, childList: true });
  setInterval(() => { watch(); if (video && !video.paused) where(); }, 100);
  // (stopped where the chosen part ends: looked at with every picture drawn)
  const look = () => {
    if (until === null || !video) return;
    if (video.currentTime >= until || video.ended) { until = null; video.pause(); tell({ done: true }); } else requestAnimationFrame(look);
  };
  addEventListener('message', async e => {
    const ask = e.source === window.top && e.data && e.data.acaSoundAsk;
    if (!ask) return;
    watch();
    if ('until' in ask) { until = ask.until; look(); }
    if (ask.light) {
      // (the smallest picture while the sound is fetched)
      try { document.getElementById('movie_player').setPlaybackQualityRange('tiny', 'tiny'); } catch (e) { /* the player's own choice */ }
    }
    // the second way, when no pieces come: the sound recorded as it plays
    if (ask.record && video && !recorder) {
      try {
        const sound = new MediaStream(video.captureStream().getAudioTracks());
        recorder = new MediaRecorder(sound, { mimeType: 'audio/webm;codecs=opus', audioBitsPerSecond: 160000 });
        const from = video.currentTime, parts = [];
        recorder.ondataavailable = d => parts.push(d.data);
        recorder.onstop = async () => {
          recorder = null;
          const piece = await new Blob(parts).arrayBuffer();
          tell({ recorded: from, piece }, [piece]);
        };
        recorder.start(1000);
      } catch (x) { recorder = null; tell({ recorded: null, why: String(x && x.message || x) }); }
    }
    if (ask.record === false && recorder) recorder.stop();
  });
})();
