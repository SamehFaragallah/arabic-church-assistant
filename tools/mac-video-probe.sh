#!/bin/bash
# (for once) tools/mac-video-probe.m with its page
set -u; cd "$(dirname "$0")/.."; O="$PWD/target/probe"; mkdir -p "$O/www"
cat > "$O/www/probe.html" <<'H'
<!doctype html><body style="margin:0;background:#000"><div id="box"></div><script>
const q = new URLSearchParams(location.search), say = m => window.webkit.messageHandlers.log.postMessage('page: ' + m);
addEventListener('message', e => {});
if (q.get('file')) { const v = document.createElement('video'); v.src = 'moving.mp4'; v.loop = true; v.style.width = '100%'; document.body.append(v); v.play(); setTimeout(() => say('file: at ' + v.currentTime + ' ' + v.videoWidth + 'x' + v.videoHeight + ' error ' + (v.error && v.error.message)), 9000); }
else { const s = document.createElement('script'); s.src = 'https://www.youtube.com/iframe_api'; document.head.append(s);
  window.onYouTubeIframeAPIReady = () => { const p = new YT.Player('box', { width: 320, height: 180, videoId: q.get('v'), playerVars: { autoplay: 1, controls: 0, playsinline: 1, mute: +q.get('mute') || 0, origin: location.origin },
    events: { onReady: e => { say('ready'); e.target.playVideo(); }, onStateChange: e => say('state ' + e.data), onError: e => say('error ' + e.data), onAutoplayBlocked: () => say('autoplay blocked') } });
    setTimeout(() => say('after 11 s: state ' + p.getPlayerState() + ' at ' + p.getCurrentTime()), 11000); }; }
</script>
H
# a file with a moving picture, made by the Mac itself
cat > "$O/mov.swift" <<'S'
import AVFoundation; import CoreGraphics
let u = URL(fileURLWithPath: CommandLine.arguments[1]); try? FileManager.default.removeItem(at: u)
let w = try! AVAssetWriter(outputURL: u, fileType: .mp4)
let i = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 640, AVVideoHeightKey: 360])
let a = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: i, sourcePixelBufferAttributes: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: 640, kCVPixelBufferHeightKey as String: 360])
w.add(i); w.startWriting(); w.startSession(atSourceTime: .zero)
for f in 0..<150 { while !i.isReadyForMoreMediaData { usleep(1000) }
  var pb: CVPixelBuffer?; CVPixelBufferPoolCreatePixelBuffer(nil, a.pixelBufferPool!, &pb); let b = pb!; CVPixelBufferLockBaseAddress(b, [])
  let p = CVPixelBufferGetBaseAddress(b)!.assumingMemoryBound(to: UInt8.self), r = CVPixelBufferGetBytesPerRow(b)
  for y in 0..<360 { for x in 0..<640 { let o = y * r + x * 4; let on = abs(x - f * 4) < 40; p[o] = on ? 255 : 40; p[o+1] = on ? 255 : UInt8(y / 2); p[o+2] = on ? 0 : 90; p[o+3] = 255 } }
  CVPixelBufferUnlockBaseAddress(b, []); a.append(b, withPresentationTime: CMTime(value: CMTimeValue(f), timescale: 30)) }
i.markAsFinished(); let s = DispatchSemaphore(value: 0); w.finishWriting { s.signal() }; s.wait(); print("moving.mp4:", w.status.rawValue)
S
swiftc -O -o "$O/mov" "$O/mov.swift" 2>&1 | grep error; "$O/mov" "$O/www/moving.mp4"
(cd "$O/www" && python3 -m http.server 8123 --bind 127.0.0.1 >/dev/null 2>&1) & H=$!
clang -fobjc-arc -framework Cocoa -framework WebKit -o "$O/probe" tools/mac-video-probe.m && (sleep 13; screencapture -x "$O/screen.png") & "$O/probe" "$O" 2>/dev/null || { sleep 6; "$O/probe" "$O"; }
kill $H; rm -rf "$O/www" "$O/mov" "$O/probe"
