// A second screen that is not there, for as long as this runs: the projector, on a Mac that has none (GitHub's). The
// classes are CoreGraphics' own and in no header. clang -fobjc-arc -framework Foundation -framework CoreGraphics
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <objc/message.h>
int main(int argc, char **argv) {
  @autoreleasepool {
    unsigned w = argc > 2 ? atoi(argv[1]) : 1280, h = argc > 2 ? atoi(argv[2]) : 720;
    Class D = NSClassFromString(@"CGVirtualDisplayDescriptor"), M = NSClassFromString(@"CGVirtualDisplayMode"),
          S = NSClassFromString(@"CGVirtualDisplaySettings"), V = NSClassFromString(@"CGVirtualDisplay");
    if (!D || !M || !S || !V) { printf("no virtual displays on this Mac\n"); return 2; }
    id d = [D new];
    [d setValue:@"Projector" forKey:@"name"];
    [d setValue:@(w) forKey:@"maxPixelsWide"];
    [d setValue:@(h) forKey:@"maxPixelsHigh"];
    [d setValue:[NSValue valueWithSize:NSMakeSize(520, 293)] forKey:@"sizeInMillimeters"];
    [d setValue:@(0x1234) forKey:@"productID"];
    [d setValue:@(0x3456) forKey:@"vendorID"];
    [d setValue:@(1) forKey:@"serialNum"];
    [d setValue:dispatch_get_main_queue() forKey:@"queue"];
    id v = ((id(*)(id, SEL, id))objc_msgSend)([V alloc], NSSelectorFromString(@"initWithDescriptor:"), d);
    id m = ((id(*)(id, SEL, unsigned, unsigned, double))objc_msgSend)([M alloc], NSSelectorFromString(@"initWithWidth:height:refreshRate:"), w, h, 60.0);
    id s = [S new];
    [s setValue:@[ m ] forKey:@"modes"];
    BOOL ok = v && ((BOOL(*)(id, SEL, id))objc_msgSend)(v, NSSelectorFromString(@"applySettings:"), s);
    printf("second screen %s: %ux%u, id %s\n", ok ? "on" : "NOT on", w, h, [[[v valueForKey:@"displayID"] description] UTF8String]);
    fflush(stdout);
    if (!ok) return 3;
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:600]];
  }
  return 0;
}
