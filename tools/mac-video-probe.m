// (for once) Why a YouTube video does not start in a Mac's web view, and whether its snapshot has the moving picture.
// clang -fobjc-arc -framework Cocoa -framework WebKit
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
@interface L : NSObject <WKScriptMessageHandler, WKNavigationDelegate>
@property NSString *n;
@end
@implementation L
- (void)userContentController:(WKUserContentController *)c didReceiveScriptMessage:(WKScriptMessage *)m { printf("[%s] %s\n", _n.UTF8String, [[m.body description] UTF8String]); fflush(stdout); }
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)w { printf("[%s] its web process stopped\n", _n.UTF8String); }
@end
static NSMutableArray *kept;
static void make(NSWindow *w, NSString *name, NSString *url, BOOL free_, NSString *ua, int i) {
  WKWebViewConfiguration *c = [WKWebViewConfiguration new];
  if (free_) c.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone;
  L *l = [L new]; l.n = name;
  [c.userContentController addScriptMessageHandler:l name:@"log"];
  NSString *js = @"(() => { const say = m => window.webkit.messageHandlers.log.postMessage(location.hostname + ': ' + m);"
    "const p = HTMLMediaElement.prototype.play; HTMLMediaElement.prototype.play = function () { const v = this; say('play() asked, muted ' + v.muted + ', src ' + (v.currentSrc||v.src||'none').slice(0,40)); const r = p.apply(v, arguments); if (r) r.then(() => say('play() ok'), e => say('play() refused: ' + e.name + ' ' + e.message)); return r; };"
    "addEventListener('error', e => { const t = e.target; if (t && t.error) say('media error ' + t.error.code + ' ' + t.error.message); }, true);"
    "if (window.top !== window) { say('MediaSource ' + !!window.MediaSource + ', Managed ' + !!window.ManagedMediaSource + ', h264 ' + (window.MediaSource && MediaSource.isTypeSupported('video/mp4; codecs=\"avc1.4d401f\"')) + ', vp9 ' + (window.MediaSource && MediaSource.isTypeSupported('video/webm; codecs=\"vp9\"')) + ', visible ' + document.visibilityState);"
    "setTimeout(() => { const v = document.querySelector('video'); let s = ''; try { s = JSON.stringify(document.getElementById('movie_player').getPlayerResponse().playabilityStatus).slice(0, 300); } catch (e) { s = 'no player: ' + e; } say('after 11 s: video ' + (v ? 'state ' + v.readyState + ' net ' + v.networkState + ' paused ' + v.paused + ' at ' + v.currentTime + ' ' + v.videoWidth + 'x' + v.videoHeight : 'none') + '; ' + s + '; words: ' + (document.body.innerText || '').trim().slice(0, 200).replace(/\\n+/g, ' | ')); }, 11000); } })();";
  [c.userContentController addUserScript:[[WKUserScript alloc] initWithSource:js injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:NO]];
  WKWebView *v = [[WKWebView alloc] initWithFrame:NSMakeRect((i % 3) * 330, (i / 3) * 190, 320, 180) configuration:c];
  v.navigationDelegate = l;
  if (ua) v.customUserAgent = ua;
  [w.contentView addSubview:v];
  [v loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:url]]];
  [kept addObject:@[ v, l ]];
}
static void shot(WKWebView *v, NSString *path) {
  WKSnapshotConfiguration *s = [WKSnapshotConfiguration new]; s.afterScreenUpdates = NO;
  NSDate *t = [NSDate date];
  [v takeSnapshotWithConfiguration:s completionHandler:^(NSImage *i, NSError *e) {
    printf("snapshot %s in %.0f ms %s\n", path.lastPathComponent.UTF8String, -[t timeIntervalSinceNow] * 1000, e ? e.localizedDescription.UTF8String : "");
    NSBitmapImageRep *r = [NSBitmapImageRep imageRepWithData:i.TIFFRepresentation];
    [[r representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:path atomically:YES]; fflush(stdout); }];
}
int main(int argc, char **argv) {
  @autoreleasepool {
    NSApplication *a = [NSApplication sharedApplication]; [a setActivationPolicy:NSApplicationActivationPolicyRegular];
    kept = [NSMutableArray new];
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(20, 100, 990, 580) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    [w makeKeyAndOrderFront:nil]; [a activateIgnoringOtherApps:YES];
    NSString *b = @"http://localhost:8123/probe.html", *safari = @"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.6 Safari/605.1.15";
    make(w, @"as the app", [b stringByAppendingString:@"?v=aqz-KE-bpKQ"], YES, nil, 0);
    make(w, @"muted", [b stringByAppendingString:@"?v=aqz-KE-bpKQ&mute=1"], YES, nil, 1);
    make(w, @"no leave", [b stringByAppendingString:@"?v=aqz-KE-bpKQ"], NO, nil, 2);
    make(w, @"as Safari", [b stringByAppendingString:@"?v=aqz-KE-bpKQ"], YES, safari, 3);
    make(w, @"a file", [b stringByAppendingString:@"?file=1"], YES, nil, 4);
    make(w, @"another video", [b stringByAppendingString:@"?v=M7lc1UVf-VE"], YES, nil, 5);
    NSString *out = [NSString stringWithUTF8String:argv[1]];
    for (int k = 0; k < 2; k++) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (12 + k) * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      for (NSArray *x in kept) shot(x[0], [out stringByAppendingFormat:@"/%@-%d.png", ((L *)x[1]).n, k]); });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 16 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ exit(0); });
    [a run];
  }
}
