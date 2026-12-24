// The stand-in for YouTube's player API (tools/sound/standin.py): what web/sound.html uses of it.
(() => {
  const home = new URL(document.currentScript.src).origin;
  class Player {
    constructor(box, o) {
      const f = document.createElement('iframe');
      f.src = `${home}/embed.html?v=${o.videoId}`;
      f.allow = 'autoplay';
      document.getElementById(box).replaceWith(f);
      this.f = f; this.s = { state: -1, t: 0, long: 0, title: '' };
      addEventListener('message', e => {
        if (e.source !== f.contentWindow || !e.data || !e.data.standin) return;
        const was = this.s.state;
        Object.assign(this.s, e.data.standin);
        if (e.data.standin.ready) o.events.onReady({ target: this });
        if (e.data.standin.error) o.events.onError({ target: this, data: e.data.standin.error });
        if (this.s.state !== was && o.events.onStateChange) o.events.onStateChange({ target: this, data: this.s.state });
      });
    }
    ask(m) { this.f.contentWindow.postMessage({ standinAsk: m }, '*'); }
    playVideo() { this.ask({ go: 'play' }); } pauseVideo() { this.ask({ go: 'pause' }); }
    seekTo(t) { this.ask({ go: 'seek', t }); } mute() { this.ask({ muted: true }); } unMute() { this.ask({ muted: false }); }
    setVolume(v) { this.ask({ volume: v }); }
    getPlayerState() { return this.s.state; } getDuration() { return this.f.src.includes('v=round') ? Math.floor(this.s.long) + 1 : this.s.long; } getCurrentTime() { return this.s.t; }
    getVideoData() { return { video_id: this.f.src.split('v=')[1], title: this.s.title, isLive: false }; }
  }
  window.YT = { Player, PlayerState: { UNSTARTED: -1, ENDED: 0, PLAYING: 1, PAUSED: 2, BUFFERING: 3, CUED: 5 } };
  setTimeout(() => window.onYouTubeIframeAPIReady && window.onYouTubeIframeAPIReady(), 50);
})();
