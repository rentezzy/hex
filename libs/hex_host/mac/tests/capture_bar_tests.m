// Headless tests for the capture bar's edge, pencil and keys, the windows it offers, and quick draw's pen, files and
// clipboard. Nothing is ordered on screen, no display is captured, and the clipboard is a private one.
// HEX_SNAP_DIR=<folder> also writes pictures of the bar and of quick draw there.
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <stdio.h>
void hex_mac_wake_ui(void) {}
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wnullability-completeness" // only a header is held to it
#import "screen_picker_mac.m"
#pragma clang diagnostic pop
#import "shot_editor_mac.m"
void hex_mac_hotkey_set_picker_intercept(hex_mac_key_intercept_fn fn) { (void)fn; }

static void spin(BOOL (^done)(void)) {
    for (int i = 0; i < 500 && !done(); i++) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, true);
    assert(done());
}
static NSEvent *key(NSString *ch, unsigned short code, NSEventModifierFlags m) {
    return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:m timestamp:0 windowNumber:0 context:nil
                          characters:ch charactersIgnoringModifiers:ch isARepeat:NO keyCode:code];
}
// Layers render by themselves offscreen; a view that draws has to be asked. A flat fill stands in for the glass.
static void paint(NSView *root, NSView *v, CGContextRef c) {
    if (v.hidden) return;
    NSRect at = [v convertRect:v.bounds toView:root];
    if ([v isKindOfClass:HexPickerButton.class] || [v isKindOfClass:HexQuickInk.class] || [v isKindOfClass:NSImageView.class]) {
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:(NSInteger)ceil(NSWidth(at) * 2) pixelsHigh:(NSInteger)ceil(NSHeight(at) * 2)
            bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        rep.size = at.size;
        [v cacheDisplayInRect:v.bounds toBitmapImageRep:rep];
        CGContextDrawImage(c, at, rep.CGImage);
        return;
    }
    for (NSView *sub in v.subviews) paint(root, sub, c);
}
static void snap(NSView *v, HexPickerBar *bar, NSColor *behind, NSString *name) {
    const char *dir = getenv("HEX_SNAP_DIR");
    if (!dir) return;
    size_t w = (size_t)NSWidth(v.bounds) * 2, h = (size_t)NSHeight(v.bounds) * 2;
    CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(NULL, w, h, 8, 0, cs, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(cs);
    CGContextSetFillColorWithColor(c, behind.CGColor);
    CGContextFillRect(c, CGRectMake(0, 0, w, h));
    CGContextScaleCTM(c, 2.0, 2.0);
    [v layoutSubtreeIfNeeded];
    [v.layer layoutIfNeeded];
    [v.layer renderInContext:c];
    if (bar) {
        NSRect g = bar->glass.view.frame;
        hg_fill(c, g, HG_PILL_R, hg_rgba(0x26282E, 0.96));
        CGContextSaveGState(c);
        CGContextTranslateCTM(c, NSMinX(g), NSMinY(g));
        for (CALayer *l in [@[ bar->pill ] arrayByAddingObjectsFromArray:bar->seams]) if (!l.hidden) hg_fill(c, l.frame, l.cornerRadius, [NSColor colorWithCGColor:l.backgroundColor]);
        CGContextRestoreGState(c);
        for (NSView *b in bar->glass.content.subviews) paint(v, b, c);
    } else paint(v, v, c);
    CGImageRef img = CGBitmapContextCreateImage(c);
    CGContextRelease(c);
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithCGImage:img];
    CGImageRelease(img);
    NSString *to = [[NSString stringWithUTF8String:dir] stringByAppendingPathComponent:name];
    assert([[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:to atomically:YES]);
}

static void test_edge(void) {
    assert(hex_picker_bar_on_bottom(HEX_PICKER_EDGE_BOTTOM, YES) && !hex_picker_bar_on_bottom(HEX_PICKER_EDGE_TOP, NO));
    assert(!hex_picker_bar_on_bottom(HEX_PICKER_EDGE_AUTO, YES) && hex_picker_bar_on_bottom(HEX_PICKER_EDGE_AUTO, NO));
    NSRect frames[] = { NSMakeRect(0, 0, 1512, 982), NSMakeRect(-1920, 300, 1920, 1080), NSMakeRect(1512, -200, 800, 600) };
    CGFloat docks[] = { 0.0, 70.0, 160.0 }, menus[] = { 0.0, 24.0, 38.0, 80.0 };
    for (int f = 0; f < 3; f++) for (int d = 0; d < 3; d++) for (int m = 0; m < 4; m++) {
        NSRect r = frames[f], vis = NSMakeRect(NSMinX(r), NSMinY(r) + docks[d], NSWidth(r), NSHeight(r) - docks[d] - menus[m]);
        CGFloat low = hex_picker_bar_y(r, vis, HG_PILL_H, YES), high = hex_picker_bar_y(r, vis, HG_PILL_H, NO);
        assert(low == docks[d] + HEX_PICKER_BAR_GAP);                                // the HUD's gap over the Dock
        assert(high + HG_PILL_H <= NSHeight(r) - menus[m] - HEX_PICKER_BAR_GAP);     // clear of the menu bar
        if (menus[m] <= 38.0) assert(high == NSHeight(r) - 64.0 - HG_PILL_H);        // where it always was
        assert(low > 0.0 && low < high);
    }
}
static NSDictionary *window(pid_t pid, int layer, double alpha, CGFloat side) {
    return @{ (__bridge NSString *)kCGWindowOwnerPID: @(pid), (__bridge NSString *)kCGWindowLayer: @(layer),
              (__bridge NSString *)kCGWindowAlpha: @(alpha), (__bridge NSString *)kCGWindowNumber: @7,
              (__bridge NSString *)kCGWindowBounds: CFBridgingRelease(CGRectCreateDictionaryRepresentation(CGRectMake(0, 0, side, side))) };
}
static void test_windows(void) {
    pid_t own = getpid(), other = own + 1;
    // The picker itself, the dictation HUD, a status-level capsule, a floating panel, and a plain window of Hex's.
    const int layers[] = { (int)HEX_PICKER_WINDOW_LEVEL, 101, 25, 3, 0 };
    for (int i = 0; i < 5; i++) assert(!hex_picker_lists_window(window(own, layers[i], 1.0, 900), own));
    assert(hex_picker_lists_window(window(other, 0, 1.0, 900), own));
    assert(!hex_picker_lists_window(window(other, 25, 1.0, 900), own));
    assert(!hex_picker_lists_window(window(other, 0, 0.0, 900), own) && !hex_picker_lists_window(window(other, 0, 1.0, 2), own));
}
static void test_pencil(void) {
    assert(hex_mac_picker_pencil() == 0);
    hex_mac_picker_prefs(HEX_PICKER_EDGE_BOTTOM, 0);
    assert(hex_mac_picker_pencil() == 1);
    HexPickerController *c = [[HexPickerController alloc] initWithMode:0 mic:YES sys:NO frozen:nil];
    for (uint64_t m = 0; m < 3; m++) { // the three screenshots share one pencil
        c->mode = m;
        [c handleDraw];
        assert(hex_mac_picker_pencil() == 2 && [c pickFlags:m] == HEX_PICKER_FLAG_DRAW);
        [c handleDraw];
        assert(hex_mac_picker_pencil() == 1 && [c pickFlags:m] == 0);
    }
    [c handleDraw];
    c->mode = 4; // Text has nothing to draw on
    [c handleDraw];
    assert(hex_mac_picker_pencil() == 2 && [c pickFlags:4] == 0);
    c->mode = 3; // a recording has its own
    assert([c pickFlags:3] == 1u);
    [c handleDraw];
    assert(hex_mac_picker_pencil() == 2 && [c pickFlags:3] == (1u | HEX_PICKER_FLAG_DRAW));
    c->completed = YES;
    [c handleDraw];
    assert(c->recDraw);
}
static void test_keys(void) {
    const uint64_t D = 2u;
    assert(picker_tap_intercept(1u, D, 0u, 1u) == 0u); // no bar, so every key is the app's
    pthread_mutex_lock(&g_picker_mu); g_open_seq = ++g_picker_seq; picker_tap_sync_locked(1u); uint64_t seq = g_open_seq; pthread_mutex_unlock(&g_picker_mu);
    for (uint64_t bit = 0; bit < 9; bit++) assert(picker_tap_intercept(1u, D, 1uLL << bit, 1u) == 0u); // any modifier
    assert(picker_tap_intercept(1u, 3u, 0u, 1u) == 0u && picker_tap_intercept(1u, D, 0u, 0u) == 0u && picker_tap_intercept(2u, D, 0u, 1u) == 0u);
    // Before the bar is up a press waits, and a second takes it back.
    assert(picker_tap_intercept(1u, D, 0u, 1u) == 1u);
    spin(^BOOL { return g_pending_draw_seq == seq; });
    assert(picker_tap_intercept(1u, D, 0u, 1u) == 1u);
    spin(^BOOL { return g_pending_draw_seq == 0u; });
    // Once it's up the press reaches it.
    HexPickerController *c = [[HexPickerController alloc] initWithMode:0 mic:NO sys:NO frozen:nil];
    c->openSeq = seq; g_picker = c;
    hex_mac_picker_prefs(HEX_PICKER_EDGE_AUTO, 0);
    assert(picker_tap_intercept(1u, D, 0u, 1u) == 1u);
    spin(^BOOL { return hex_mac_picker_pencil() == 2u; });
    g_picker = nil;
    pthread_mutex_lock(&g_picker_mu); g_picker_close_seq = seq; picker_tap_sync_locked(0u); pthread_mutex_unlock(&g_picker_mu);
    assert(picker_tap_intercept(1u, D, 0u, 1u) == 0u);

    assert(hex_picker_is_plain_d(key(@"d", 2, 0)) && hex_picker_is_plain_d(key(@"D", 2, NSEventModifierFlagCapsLock)));
    assert(hex_picker_is_plain_d(key(@"d", 4, 0)) && !hex_picker_is_plain_d(key(@"e", 2, 0)) && hex_picker_is_plain_d(key(@"в", 2, 0)));
    const NSEventModifierFlags held[] = { NSEventModifierFlagCommand, NSEventModifierFlagControl, NSEventModifierFlagOption, NSEventModifierFlagShift };
    for (int i = 0; i < 4; i++) assert(!hex_picker_is_plain_d(key(@"d", 2, held[i])));
}
static void test_bar(void) {
    NSString *const names[] = { @"area", @"window", @"screen", @"record", @"text" };
    for (int bottom = 0; bottom < 2; bottom++) {
        NSView *host = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 1280, 420)];
        host.wantsLayer = YES;
        HexPickerBar *bar = [[HexPickerBar alloc] initOn:host target:nil modeAction:NULL mic:NULL audio:NULL start:NULL cancel:NULL];
        bar->bottom = bottom;
        bar->restY = hex_picker_bar_y(host.frame, NSMakeRect(0, 70, 1280, 320), HG_PILL_H, bottom);
        CGFloat pencilX = -1.0, left = -1.0;
        for (uint64_t m = 0; m < 5; m++) {
            [bar setDraw:m != 1];
            [bar showMode:m mic:YES audio:NO];
            bar->width = hg_at(bar->width.to);
            [bar drop];
            [bar place];
            assert(NSMinY(bar->glass.view.frame) == bar->restY && bar->pencil.hidden == (m == 4) && bar->pencil->on == (m != 1));
            assert([bar->pencil.accessibilityLabel hasPrefix:m == 3 ? @"Draw while" : @"Draw on"]);
            if (left < 0.0) { left = NSMinX(bar->glass.view.frame); pencilX = NSMinX(bar->pencil.frame); }
            assert(NSMinX(bar->glass.view.frame) == left && NSMinX(bar->pencil.frame) == pencilX); // neither ever moves
            if (m != 4) assert(NSMaxX(bar->pencil.frame) < NSMinX(bar->cancel.frame));
            snap(host, bar, [NSColor colorWithSRGBRed:0.20 green:0.24 blue:0.30 alpha:1.0], [NSString stringWithFormat:@"capture-bar-%@-%@.png", bottom ? @"bottom" : @"top", names[m]]);
        }
    }
}

// ---- Quick draw ----
static CGImageRef picture(int w, int h) CF_RETURNS_RETAINED {
    CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3);
    CGContextRef c = CGBitmapContextCreate(NULL, (size_t)w, (size_t)h, 8, 0, cs, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(cs);
    CGContextSetRGBFillColor(c, 0.93, 0.94, 0.96, 1.0);
    CGContextFillRect(c, CGRectMake(0, 0, w, h));
    CGContextSetRGBFillColor(c, 0.25, 0.45, 0.85, 1.0);
    CGContextFillRect(c, CGRectMake(w * 0.1, h * 0.55, w * 0.35, h * 0.3));
    CGImageRef i = CGBitmapContextCreateImage(c);
    CGContextRelease(c);
    return i;
}
static HexQuickShot *shot(int w, int h, NSString *file) {
    HexQuickShot *s = [HexQuickShot new];
    s->image = picture(w, h); s->file = [file dataUsingEncoding:NSUTF8StringEncoding]; s->quality = 0.9; s->dpi = 144.0;
    return s;
}
static HexQuickDraw *editor(HexQuickShot *s, NSString *path, BOOL kept) {
    return [[HexQuickDraw alloc] initWithShot:s path:path kept:kept backing:2.0 room:NSMakeRect(0, 0, 1280, 800)];
}
static NSString *text(NSString *path) { return [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil]; }
static BOOL there(NSString *path) { return [NSFileManager.defaultManager fileExistsAtPath:path]; }
static uint64_t took(NSString **path) {
    uint8_t buf[4096]; uint64_t act = 9;
    uint64_t n = hex_mac_quick_draw_poll(&act, 1, buf, sizeof buf);
    if (path) *path = [[NSString alloc] initWithBytes:buf length:(NSUInteger)n encoding:NSUTF8StringEncoding];
    return act;
}
static void scribble(HexQuickInk *ink) {
    [ink begin:CGPointMake(NSWidth(ink.bounds) * 0.3, NSHeight(ink.bounds) * 0.5)];
    for (int i = 1; i <= 60; i++) [ink extend:CGPointMake(NSWidth(ink.bounds) * (0.3 + 0.4 * i / 60.0), NSHeight(ink.bounds) * (0.5 + 0.2 * sin(i * 0.3)))];
}
static void test_fit(void) {
    CGSize room = CGSizeMake(1232, 752);
    CGSize a = qd_fit(CGSizeMake(1200, 800), 2.0, room), b = qd_fit(CGSizeMake(5120, 2880), 2.0, room), c = qd_fit(CGSizeMake(40, 20), 2.0, room);
    assert(a.width == 600 && a.height == 400);                                             // its real size
    assert(b.width <= room.width && b.height <= room.height && fabs(b.width / b.height - 16.0 / 9.0) < 0.01);
    assert(c.width == 80 && c.height == 40);                                               // a sliver is enlarged, four times at most
    assert(qd_fit(CGSizeMake(4000, 1), 2.0, room).height == 1);
}
static void test_pen(void) {
    HexQuickDraw *q = editor(shot(1200, 800, @"o"), @"/nonexistent/x.png", NO);
    HexQuickInk *ink = q->ink;
    assert(NSWidth(ink.bounds) == 600 && ink->marks.count == 0 && [ink scale] == 2.0);
    [ink begin:CGPointMake(10, 10)];
    [ink extend:CGPointMake(2000, -50)];
    assert(CGPointEqualToPoint(ink->stroke.points.lastObject.pointValue, CGPointMake(1200, 0))); // stays on the picture
    [ink end];
    assert(ink->marks.count == 1);
    [ink begin:CGPointMake(5, 5)];
    assert([q key:key(@"\x1b", 53, 0)] && ink->stroke == nil && ink->marks.count == 1 && took(NULL) == 0); // Esc drops the stroke, not the editor
    [ink extend:CGPointMake(50, 50)];
    [ink end];
    assert(ink->marks.count == 1); // and the rest of that drag draws nothing
    assert(![q key:key(@"z", 6, 0)] && ![q key:key(@"z", 6, NSEventModifierFlagCommand | NSEventModifierFlagShift)]);
    assert([q key:key(@"z", 6, NSEventModifierFlagCommand)] && ink->marks.count == 0);
    assert([q key:key(@"z", 6, NSEventModifierFlagCommand)] && ink->marks.count == 0);
    scribble(ink);
    [ink end];
    snap(q->panel.contentView, nil, NSColor.clearColor, @"quick-draw.png");
    [q say:@"Couldn’t save the screenshot. Your drawing is still here. Press Return to try again."];
    assert(NSWidth(q->note.frame) > 300 && !q->note.isVisible && !q->panel.isVisible);
    snap(q->note.contentView, nil, NSColor.clearColor, @"quick-draw-note.png");
    [q shut];
}
static void test_flatten(void) {
    HexQuickShot *s = shot(1200, 800, @"o");
    HexQuickDraw *q = editor(s, @"/nonexistent/x.png", NO);
    [q->ink begin:CGPointMake(100, 300)];
    [q->ink extend:CGPointMake(500, 300)];
    [q->ink end];
    NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:qd_flatten(s, q->ink->marks, [q->ink scale])];
    assert(rep.pixelsWide == 1200 && rep.pixelsHigh == 800 && rep.size.width == 600.0); // every pixel, at 144 dpi
    assert(CGColorSpaceIsWideGamutRGB(rep.colorSpace.CGColorSpace));
    int thick = 0;
    for (int y = 580; y < 620; y++) { NSColor *c = [rep colorAtX:600 y:y]; if (fabs(c.redComponent - c.blueComponent) > 0.2) thick++; }
    assert(thick >= 7 && thick <= 9); // four points of pen are eight pixels
    [q shut];
}
static void test_pairs(NSString *dir) {
    NSData *o = [@"original" dataUsingEncoding:NSUTF8StringEncoding], *e = [@"edited" dataUsingEncoding:NSUTF8StringEncoding];
    NSString *(^at)(NSString *) = ^(NSString *n) { return [dir stringByAppendingPathComponent:n]; };
    NSString *wrote = nil;
    assert([qd_save_pair(at(@"new/A.png"), o, e, &wrote) isEqualToString:at(@"new/A (edited).png")] && [wrote isEqualToString:at(@"new/A.png")]);
    assert([text(at(@"new/A.png")) isEqualToString:@"original"] && [text(at(@"new/A (edited).png")) isEqualToString:@"edited"]);
    // Either name being taken moves both on.
    assert([@"mine" writeToFile:at(@"B (edited).png") atomically:YES encoding:NSUTF8StringEncoding error:nil]);
    assert([qd_save_pair(at(@"B.png"), o, e, &wrote) isEqualToString:at(@"B (2) (edited).png")] && [wrote isEqualToString:at(@"B (2).png")]);
    assert(!there(at(@"B.png")) && [text(at(@"B (edited).png")) isEqualToString:@"mine"]);
    // An original that's saved is left as it is.
    assert([@"kept" writeToFile:at(@"C.png") atomically:YES encoding:NSUTF8StringEncoding error:nil]);
    assert([qd_save_pair(at(@"C.png"), nil, e, &wrote) isEqualToString:at(@"C (edited).png")] && wrote == nil);
    assert([qd_save_pair(at(@"C.png"), nil, e, &wrote) isEqualToString:at(@"C (edited 2).png")] && [text(at(@"C.png")) isEqualToString:@"kept"]);
    // A link in the way is a taken name, never followed.
    assert(symlink("elsewhere", at(@"D.png").fileSystemRepresentation) == 0);
    assert([qd_save_pair(at(@"D.png"), o, e, &wrote) isEqualToString:at(@"D (2) (edited).png")] && !there(at(@"elsewhere")));
    // The edited copy's name is too long for the disk, so the original goes too.
    NSString *longest = [[@"" stringByPaddingToLength:248 withString:@"n" startingAtIndex:0] stringByAppendingString:@".png"];
    assert(qd_save_pair(at(longest), o, e, &wrote) == nil && wrote == nil && !there(at(longest)));
}
static void test_save(NSString *dir) {
    g_qd_board = [NSPasteboard pasteboardWithUniqueName];
    NSString *path = [dir stringByAppendingPathComponent:@"Shot.png"], *edited = [dir stringByAppendingPathComponent:@"Shot (edited).png"], *got = nil;
    // With Save off nothing is on disk until Return, which writes both.
    HexQuickDraw *q = editor(shot(300, 200, @"the original"), path, NO);
    scribble(q->ink);
    assert([q key:key(@"\r", 36, 0)] && q->saving && !there(path));
    [q close]; // a save under way finishes
    __block uint64_t act = 0;
    __block NSString *told = nil;
    spin(^BOOL { NSString *p = nil; if (!act) { act = took(&p); told = p; } return act != 0; });
    assert(act == QD_SAVED && [told isEqualToString:edited] && [text(path) isEqualToString:@"the original"]);
    assert([[g_qd_board dataForType:NSPasteboardTypePNG] isEqualToData:[NSData dataWithContentsOfFile:edited]]);
    assert([[g_qd_board stringForType:NSPasteboardTypeFileURL] isEqualToString:[NSURL fileURLWithPath:edited].absoluteString] && took(NULL) == 0);
    // Where neither can be written the editor stays, with the drawing, and says so; closing it then drops only that.
    NSString *file = [dir stringByAppendingPathComponent:@"not-a-folder"];
    assert([@"x" writeToFile:file atomically:YES encoding:NSUTF8StringEncoding error:nil]);
    NSInteger before = g_qd_board.changeCount;
    q = editor(shot(300, 200, @"o"), [file stringByAppendingPathComponent:@"S.png"], NO);
    scribble(q->ink);
    [q save];
    spin(^BOOL { return !q->saving; });
    assert(q->note != nil && q->ink->marks.count == 1 && took(NULL) == 0 && g_qd_board.changeCount == before);
    assert([q key:key(@"w", 13, NSEventModifierFlagCommand)] && took(&got) == QD_CLOSED && got.length == 0);
    // Esc hands back an original that's saved, untouched, and leaves no copy.
    NSString *kept = [dir stringByAppendingPathComponent:@"Kept.png"];
    assert([@"kept" writeToFile:kept atomically:YES encoding:NSUTF8StringEncoding error:nil]);
    q = editor(shot(300, 200, @"o"), kept, YES);
    scribble(q->ink);
    [q->ink end];
    assert([q key:key(@"\x1b", 53, 0)] && took(&got) == QD_CLOSED && [got isEqualToString:kept] && [text(kept) isEqualToString:@"kept"]);
    assert(!there([dir stringByAppendingPathComponent:@"Kept (edited).png"]) && g_qd_board.changeCount == before);
    [g_qd_board releaseGlobally];
    g_qd_board = nil;
    // Nothing held, nothing opened.
    assert(hex_mac_quick_draw_open((const uint8_t *)"/x.png", 6, 0) == 0 && hex_mac_quick_draw_close_all() == 1);
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        test_edge();
        test_windows();
        test_pencil();
        test_keys();
        test_bar();
        test_fit();
        test_pen();
        test_flatten();
        char tmp[] = "/tmp/hx-capture-bar-XXXXXX";
        assert(mkdtemp(tmp));
        NSString *dir = [NSString stringWithUTF8String:tmp];
        test_pairs(dir);
        test_save(dir);
        [NSFileManager.defaultManager removeItemAtPath:dir error:nil];
        for (NSWindow *w in NSApp.windows) assert(!w.isVisible);
        printf("ok: capture_bar_tests (edge, windows, pencil, keys, bar, fit, pen, flatten, pairs, save)\n");
    }
    return 0;
}
