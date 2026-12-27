// Quick draw: a screenshot, a pen, and nothing else. Return copies the drawing and saves it beside the untouched
// original; Escape or Command-W drops only the drawing. Marks are the screenshot editor's (shot_editor_render.h).
//   - The original was saved and copied as the settings say before this opens, so nothing here can lose it.
//   - Files are only ever created. A name that is taken gets a number, and a failure removes what it wrote.
#ifndef HEX_SHOT_QUICK_DRAW_H
#define HEX_SHOT_QUICK_DRAW_H

#import "shot_editor_render.h"
#import "shot_quick_draw_hold.h"

enum { QD_SAVED = 1, QD_CLOSED = 2 };
static const CGFloat QD_PEN = 4.0, QD_EDGE = 24.0, QD_ROUND = 10.0; // points on screen

@interface HexQuickShot : NSObject { @public CGImageRef image; NSData *file; BOOL jpeg; double quality, dpi; } @end
@implementation HexQuickShot
- (void)dealloc { if (image) CGImageRelease(image); }
@end

static pthread_mutex_t g_qd_lock = PTHREAD_MUTEX_INITIALIZER;
static HexQuickShot *g_qd_held = nil;
static NSMutableArray<NSArray *> *g_qd_done = nil; // @[ what, path ] for the app to collect
static NSPasteboard *g_qd_board = nil;             // nil is the general one; tests have their own

void hex_mac_quick_draw_hold(CGImageRef image, NSData *file, BOOL jpeg, double quality, double dpi) {
    HexQuickShot *s = nil;
    if (image && file.length) {
        s = [HexQuickShot new];
        s->image = CGImageRetain(image); s->file = [file copy]; s->jpeg = jpeg; s->quality = quality; s->dpi = dpi;
    }
    pthread_mutex_lock(&g_qd_lock); g_qd_held = s; pthread_mutex_unlock(&g_qd_lock);
}
static void qd_post(int what, NSString *path) {
    pthread_mutex_lock(&g_qd_lock);
    if (!g_qd_done) g_qd_done = [NSMutableArray array];
    [g_qd_done addObject:@[ @(what), path ?: @"" ]];
    pthread_mutex_unlock(&g_qd_lock);
#ifndef HEX_PARITY_SNAPSHOT
    hex_mac_wake_ui();
#endif
}

// ---- Files ----
// 1 when written, 0 when the name is taken, -1 when it can't be. Never touches a file that is already there.
static int qd_write_new(NSString *path, NSData *data) {
    const char *p = path.fileSystemRepresentation;
    int fd = open(p, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
    if (fd < 0) return errno == EEXIST ? 0 : -1;
    const uint8_t *b = data.bytes;
    BOOL ok = YES;
    for (size_t off = 0; ok && off < data.length;) {
        ssize_t n = write(fd, b + off, data.length - off);
        if (n > 0) off += (size_t)n;
        else if (!(n < 0 && errno == EINTR)) ok = NO;
    }
    while (ok && fsync(fd) != 0) ok = errno == EINTR;
    if (close(fd) != 0) ok = NO;
    if (!ok) unlink(p);
    return ok ? 1 : -1;
}
// "Shot.png" and "Shot (edited).png", both or neither. `original` is nil when `path` is already saved, and only its
// pair is written. When a name is taken the two move on together: "Shot (2).png" and "Shot (2) (edited).png".
static NSString *qd_save_pair(NSString *path, NSData *original, NSData *edited, NSString **wroteOriginal) {
    if (wroteOriginal) *wroteOriginal = nil;
    if (!path.length || !edited.length) return nil;
    [NSFileManager.defaultManager createDirectoryAtPath:path.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
    NSString *stem = path.stringByDeletingPathExtension, *ext = path.pathExtension;
    for (int n = 1; n < 1000; n++) {
        NSString *num = n > 1 ? [NSString stringWithFormat:@" (%d)", n] : @"";
        NSString *first = original ? [NSString stringWithFormat:@"%@%@.%@", stem, num, ext] : nil;
        NSString *second = original ? [NSString stringWithFormat:@"%@%@ (edited).%@", stem, num, ext]
                                    : [NSString stringWithFormat:@"%@ (edited%@).%@", stem, n > 1 ? [NSString stringWithFormat:@" %d", n] : @"", ext];
        if (first) {
            int got = qd_write_new(first, original);
            if (got < 0) return nil;
            if (got == 0) continue;
        }
        int got = qd_write_new(second, edited);
        if (got == 1) { if (wroteOriginal) *wroteOriginal = first; return second; }
        if (first) unlink(first.fileSystemRepresentation);
        if (got < 0) return nil;
    }
    return nil;
}
static BOOL qd_copy(NSString *path, NSData *data, BOOL jpeg) {
    NSPasteboardItem *item = [NSPasteboardItem new];
    if (![item setData:data forType:jpeg ? UTTypeJPEG.identifier : NSPasteboardTypePNG]) return NO;
    [item setString:[NSURL fileURLWithPath:path].absoluteString forType:NSPasteboardTypeFileURL];
    NSPasteboard *pb = g_qd_board ?: NSPasteboard.generalPasteboard;
    [pb clearContents];
    return [pb writeObjects:@[ item ]];
}
// The picture with its marks, at its own size and in its own colours. `scale` is image pixels to a point of pen.
static NSData *qd_flatten(HexQuickShot *s, NSArray<SeMark *> *marks, CGFloat scale) {
    size_t w = CGImageGetWidth(s->image), h = CGImageGetHeight(s->image);
    CGColorSpaceRef own = CGImageGetColorSpace(s->image);
    BOOL usable = own && CGColorSpaceGetModel(own) == kCGColorSpaceModelRGB && CGColorSpaceSupportsOutput(own);
    CGColorSpaceRef cs = usable ? CGColorSpaceRetain(own) : CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef ctx = CGBitmapContextCreate(NULL, w, h, 8, 0, cs, (CGBitmapInfo)kCGBitmapByteOrder32Host | (CGBitmapInfo)kCGImageAlphaPremultipliedFirst);
    CGColorSpaceRelease(cs);
    if (!ctx) return nil;
    CGContextDrawImage(ctx, CGRectMake(0, 0, w, h), s->image);
    CGContextTranslateCTM(ctx, 0, h);
    CGContextScaleCTM(ctx, 1.0, -1.0);
    for (SeMark *m in marks) se_draw_mark(ctx, m, s->image, CGSizeMake(w, h), 1.0, scale, 0);
    CGImageRef flat = CGBitmapContextCreateImage(ctx);
    CGContextRelease(ctx);
    if (!flat) return nil;
    NSMutableData *out = [NSMutableData data];
    CGImageDestinationRef dst = CGImageDestinationCreateWithData((__bridge CFMutableDataRef)out, (__bridge CFStringRef)(s->jpeg ? UTTypeJPEG : UTTypePNG).identifier, 1, NULL);
    BOOL ok = NO;
    if (dst) {
        NSMutableDictionary *props = [NSMutableDictionary dictionary];
        props[(__bridge NSString *)kCGImagePropertyDPIWidth] = props[(__bridge NSString *)kCGImagePropertyDPIHeight] = @(s->dpi);
        if (s->jpeg) props[(__bridge NSString *)kCGImageDestinationLossyCompressionQuality] = @(fmin(fmax(s->quality, 0.1), 1.0));
        CGImageDestinationAddImage(dst, flat, (__bridge CFDictionaryRef)props);
        ok = CGImageDestinationFinalize(dst);
        CFRelease(dst);
    }
    CGImageRelease(flat);
    return ok && out.length ? out : nil;
}
// How big the picture is on a screen with `room`: its real size, smaller to fit, larger when it's too small to draw on.
static CGSize qd_fit(CGSize px, CGFloat backing, CGSize room) {
    CGFloat w = fmax(px.width / fmax(backing, 1.0), 1.0), h = fmax(px.height / fmax(backing, 1.0), 1.0);
    CGFloat k = fmin(fmin(room.width / w, room.height / h), fmin(4.0, fmax(1.0, 320.0 / fmax(w, h))));
    return CGSizeMake(fmax(1.0, round(w * k)), fmax(1.0, round(h * k)));
}

// ---- The pen ----
@interface HexQuickInk : NSView {
@public
    NSMutableArray<SeMark *> *marks; // points in image pixels, y down
    SeMark *stroke;
    CGSize px;
    NSCursor *pen;
}
- (void)begin:(CGPoint)at;
- (void)extend:(CGPoint)at;
- (void)end;
- (BOOL)cancelStroke;
- (void)undo;
@end
@implementation HexQuickInk
- (instancetype)initWithFrame:(NSRect)f px:(CGSize)size {
    if (!(self = [super initWithFrame:f])) return nil;
    px = size;
    marks = [NSMutableArray array];
    self.wantsLayer = YES;
    NSColor *ink = se_nscolor(se_rgba(se_style_default().color, 1.0));
    NSImage *dot = [NSImage imageWithSize:NSMakeSize(12, 12) flipped:NO drawingHandler:^BOOL(NSRect r) {
        CGContextRef c = NSGraphicsContext.currentContext.CGContext;
        hg_fill(c, CGRectInset(r, 3.0, 3.0), 3.0, hg_white(1.0));
        hg_fill(c, CGRectInset(r, 4.0, 4.0), 2.0, ink);
        return YES;
    }];
    pen = [[NSCursor alloc] initWithImage:dot hotSpot:NSMakePoint(6, 6)];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect options:NSTrackingCursorUpdate | NSTrackingMouseMoved | NSTrackingActiveAlways | NSTrackingInVisibleRect owner:self userInfo:nil]];
    self.accessibilityElement = YES;
    self.accessibilityRole = NSAccessibilityImageRole;
    self.accessibilityLabel = @"Screenshot to draw on. Return copies and saves it, Escape closes it.";
    return self;
}
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)e { (void)e; return YES; }
- (CGFloat)scale { return px.width / fmax(NSWidth(self.bounds), 1.0); }
- (CGPoint)point:(CGPoint)v {
    CGFloat k = [self scale];
    return CGPointMake(fmin(fmax(v.x * k, 0.0), px.width), fmin(fmax(v.y * k, 0.0), px.height));
}
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    CGContextRef ctx = NSGraphicsContext.currentContext.CGContext;
    CGFloat k = [self scale];
    for (SeMark *m in marks) se_draw_mark(ctx, m, NULL, px, 1.0 / k, k, 0);
    if (stroke) se_draw_mark(ctx, stroke, NULL, px, 1.0 / k, k, 0);
}
- (void)begin:(CGPoint)at {
    SeStyle st = se_style_default();
    st.size = (typeof(st.size))QD_PEN;
    stroke = [SeMark markWithTool:SE_TOOL_PEN at:[self point:at] style:st];
    self.needsDisplay = YES;
}
- (void)extend:(CGPoint)at {
    if (!stroke) return;
    CGPoint p = [self point:at], q = stroke.points.lastObject.pointValue;
    CGFloat k = [self scale], pad = QD_PEN;
    if (hypot(p.x - q.x, p.y - q.y) < 0.75 * k) return;
    [stroke.points addObject:[NSValue valueWithPoint:p]];
    CGRect seg = CGRectMake(fmin(p.x, q.x) / k, fmin(p.y, q.y) / k, fabs(p.x - q.x) / k, fabs(p.y - q.y) / k);
    [self setNeedsDisplayInRect:CGRectInset(seg, -pad, -pad)];
}
- (void)end {
    if (stroke) [marks addObject:stroke];
    stroke = nil;
}
- (BOOL)cancelStroke { // the rest of the drag draws nothing
    if (!stroke) return NO;
    stroke = nil;
    self.needsDisplay = YES;
    return YES;
}
- (void)undo {
    if ([self cancelStroke]) return;
    if (marks.count) [marks removeLastObject];
    self.needsDisplay = YES;
}
- (void)mouseDown:(NSEvent *)e { [self.window makeKeyWindow]; [self begin:[self convertPoint:e.locationInWindow fromView:nil]]; }
- (void)mouseDragged:(NSEvent *)e { [self extend:[self convertPoint:e.locationInWindow fromView:nil]]; }
- (void)mouseUp:(NSEvent *)e { [self extend:[self convertPoint:e.locationInWindow fromView:nil]]; [self end]; }
- (void)cursorUpdate:(NSEvent *)e { (void)e; [pen set]; }
- (void)mouseMoved:(NSEvent *)e { (void)e; [pen set]; }
@end

// ---- Its window ----
@interface HexQuickPanel : NSPanel @property (nonatomic, copy) BOOL (^onKey)(NSEvent *); @end
@implementation HexQuickPanel
- (BOOL)canBecomeKeyWindow { return YES; }
- (void)keyDown:(NSEvent *)e { if (!self.onKey || !self.onKey(e)) [super keyDown:e]; }
- (BOOL)performKeyEquivalent:(NSEvent *)e { return (self.onKey && self.onKey(e)) || [super performKeyEquivalent:e]; }
@end

static BOOL qd_is_key(NSEvent *e, NSString *letter, unsigned short code) {
    NSString *ch = e.charactersIgnoringModifiers.lowercaseString;
    return [ch isEqualToString:letter] || (e.keyCode == code && ch.length > 0 && [ch characterAtIndex:0] > 127);
}
static dispatch_group_t qd_writes(void) {
    static dispatch_group_t g;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ g = dispatch_group_create(); });
    return g;
}

@interface HexQuickDraw : NSObject {
@public
    HexQuickShot *shot;
    NSString *path;  // the original's, saved or not
    BOOL kept, saving; // kept: the original is already at `path`
    HexQuickInk *ink;
    HexQuickPanel *panel, *note;
}
- (instancetype)initWithShot:(HexQuickShot *)s path:(NSString *)p kept:(BOOL)k backing:(CGFloat)backing room:(NSRect)room;
- (void)show;
- (void)save;
- (void)close;
- (void)shut;
- (BOOL)key:(NSEvent *)e;
@end
static NSMutableSet<HexQuickDraw *> *g_qd_open = nil; // main thread

@implementation HexQuickDraw
- (instancetype)initWithShot:(HexQuickShot *)s path:(NSString *)p kept:(BOOL)k backing:(CGFloat)backing room:(NSRect)room {
    if (!(self = [super init])) return nil;
    shot = s; path = [p copy]; kept = k;
    CGSize px = CGSizeMake(CGImageGetWidth(s->image), CGImageGetHeight(s->image));
    CGSize at = qd_fit(px, backing, NSInsetRect(room, QD_EDGE, QD_EDGE).size);
    NSRect r = NSMakeRect(round(NSMidX(room) - at.width * 0.5), round(NSMidY(room) - at.height * 0.5), at.width, at.height);
    panel = [[HexQuickPanel alloc] initWithContentRect:r styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:YES];
    panel.title = @"Draw on Screenshot";
    panel.opaque = NO; panel.backgroundColor = NSColor.clearColor; panel.hasShadow = YES;
    panel.level = NSFloatingWindowLevel; panel.hidesOnDeactivate = NO; panel.releasedWhenClosed = NO;
    panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
    NSRect b = NSMakeRect(0, 0, at.width, at.height);
    NSView *page = [[NSView alloc] initWithFrame:b];
    page.wantsLayer = YES;
    CALayer *l = page.layer, *pic = hg_still([CALayer layer]);
    l.cornerRadius = fmin(QD_ROUND, fmin(at.width, at.height) * 0.25);
    l.masksToBounds = YES;
    l.borderWidth = 0.5;
    l.borderColor = hg_white(0.24).CGColor;
    pic.frame = b;
    pic.contents = (__bridge id)s->image;
    pic.minificationFilter = kCAFilterTrilinear;
    [l addSublayer:pic];
    ink = [[HexQuickInk alloc] initWithFrame:b px:px];
    [page addSubview:ink];
    panel.contentView = page;
    panel.initialFirstResponder = ink;
    __weak HexQuickDraw *ws = self;
    panel.onKey = ^BOOL(NSEvent *e) { return [ws key:e]; };
    return self;
}
- (void)show {
    [panel orderFrontRegardless];
    [panel makeKeyWindow];
    [panel makeFirstResponder:ink];
}
- (BOOL)key:(NSEvent *)e {
    NSEventModifierFlags m = e.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagShift | NSEventModifierFlagOption | NSEventModifierFlagControl);
    if (m == NSEventModifierFlagCommand && qd_is_key(e, @"z", 6)) { if (!saving) [ink undo]; return YES; }
    if (m == NSEventModifierFlagCommand && qd_is_key(e, @"w", 13)) { if (!e.isARepeat) [self close]; return YES; }
    if (m != 0) return NO;
    if (e.keyCode == 53) { if (!e.isARepeat && !(!saving && [ink cancelStroke])) [self close]; return YES; }
    if (e.keyCode == 36 || e.keyCode == 76) { if (!e.isARepeat) [self save]; return YES; }
    return NO;
}
- (void)hush {
    if (!note) return;
    [panel removeChildWindow:note];
    [note orderOut:nil];
    note = nil;
}
- (void)save {
    if (saving) return;
    saving = YES;
    [self hush];
    [ink end];
    NSMutableArray<SeMark *> *marks = [NSMutableArray array];
    for (SeMark *m in ink->marks) [marks addObject:[m copy]];
    CGFloat scale = [ink scale];
    HexQuickShot *s = shot;
    NSString *p = path;
    BOOL k = kept;
    dispatch_group_async(qd_writes(), dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        @autoreleasepool {
            NSData *edited = qd_flatten(s, marks, scale);
            NSString *original = nil, *at = edited ? qd_save_pair(p, k ? nil : s->file, edited, &original) : nil;
            dispatch_async(dispatch_get_main_queue(), ^{ [self wrote:at original:original data:edited]; });
        }
    });
}
- (void)wrote:(NSString *)at original:(NSString *)original data:(NSData *)edited {
    saving = NO;
    if (at && !qd_copy(at, edited, shot->jpeg)) { // all of it or none of it, so trying again starts clean
        unlink(at.fileSystemRepresentation);
        if (original) unlink(original.fileSystemRepresentation);
        [self say:@"Couldn’t copy the screenshot, so nothing was saved. Press Return to try again."];
        return;
    }
    if (!at) { [self say:@"Couldn’t save the screenshot. Your drawing is still here. Press Return to try again."]; return; }
    qd_post(QD_SAVED, at);
    [self shut];
}
- (void)say:(NSString *)words {
    [self hush];
    CGFloat w = hg_text_w(words, HG_F_BODY) + 32.0;
    NSRect at = panel.frame, room = panel.screen ? panel.screen.visibleFrame : at;
    CGFloat x = fmax(NSMinX(room) + 8.0, fmin(NSMidX(at) - w * 0.5, NSMaxX(room) - w - 8.0));
    NSRect r = NSMakeRect(round(x), round(fmax(NSMinY(at) + 16.0, NSMinY(room) + 8.0)), w, 36.0);
    note = [[HexQuickPanel alloc] initWithContentRect:r styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:YES];
    note.opaque = NO; note.backgroundColor = NSColor.clearColor; note.ignoresMouseEvents = YES; note.releasedWhenClosed = NO; note.hidesOnDeactivate = NO;
    NSImageView *v = [NSImageView imageViewWithImage:[NSImage imageWithSize:r.size flipped:NO drawingHandler:^BOOL(NSRect b) {
        CGContextRef c = NSGraphicsContext.currentContext.CGContext;
        hg_fill(c, b, 18.0, hg_rgba(HG_SMOKE, 0.94));
        hg_text(c, words, HG_F_BODY, 16.0, NSMidY(b), NSWidth(b) - 32.0, -1, hg_white(0.95));
        return YES;
    }]];
    v.accessibilityLabel = words;
    note.contentView = v;
    if (panel.isVisible) { [panel addChildWindow:note ordered:NSWindowAbove]; [panel makeKeyWindow]; }
    NSAccessibilityPostNotificationWithUserInfo(panel, NSAccessibilityAnnouncementRequestedNotification,
        @{ NSAccessibilityAnnouncementKey: words, NSAccessibilityPriorityKey: @(NSAccessibilityPriorityHigh) });
}
- (void)close {
    if (saving) return;
    qd_post(QD_CLOSED, kept ? path : @"");
    [self shut];
}
- (void)shut {
    panel.onKey = nil;
    [self hush];
    [panel orderOut:nil];
    [NSCursor.arrowCursor set];
    [g_qd_open removeObject:self];
}
@end

// ---- Exported C ABI ----
// Opens on the shot the last capture held. `path` is where the original is, or would be when `kept` is 0.
uint64_t hex_mac_quick_draw_open(const uint8_t *path, uint64_t len, uint64_t kept) {
    pthread_mutex_lock(&g_qd_lock); HexQuickShot *shot = g_qd_held; g_qd_held = nil; pthread_mutex_unlock(&g_qd_lock);
    if (!shot || !NSApp || !path || len == 0 || len >= SE_PATH_MAX || memchr(path, 0, (size_t)len)) return 0;
    NSString *p = [[NSString alloc] initWithBytes:path length:(NSUInteger)len encoding:NSUTF8StringEncoding];
    if (!p) return 0;
    void (^open)(void) = ^{ @autoreleasepool {
        NSScreen *on = NSScreen.mainScreen;
        for (NSScreen *s in NSScreen.screens) if (NSMouseInRect(NSEvent.mouseLocation, s.frame, NO)) on = s;
        CGFloat backing = shot->dpi > 100.0 ? on.backingScaleFactor : 1.0;
        HexQuickDraw *q = [[HexQuickDraw alloc] initWithShot:shot path:p kept:kept != 0 backing:backing room:on ? on.visibleFrame : NSMakeRect(0, 0, 1280, 800)];
        if (!g_qd_open) g_qd_open = [NSMutableSet set];
        [g_qd_open addObject:q];
        [q show];
    } };
    if (NSThread.isMainThread) open(); else dispatch_async(dispatch_get_main_queue(), open);
    return 1;
}
// Returns the path's length. `out_action` is 1 with the edited copy, or 2 with the original where it's saved.
uint64_t hex_mac_quick_draw_poll(uint64_t *out_action, uint64_t action_cap, uint8_t *out, uint64_t cap) {
    if (out_action && action_cap) out_action[0] = 0;
    pthread_mutex_lock(&g_qd_lock);
    NSArray *next = g_qd_done.firstObject;
    if (next) [g_qd_done removeObjectAtIndex:0];
    pthread_mutex_unlock(&g_qd_lock);
    if (!next) return 0;
    if (out_action && action_cap) out_action[0] = [next[0] unsignedLongLongValue];
    NSData *d = [next[1] dataUsingEncoding:NSUTF8StringEncoding];
    if (!out || d.length > cap) return 0;
    memcpy(out, d.bytes, d.length);
    return d.length;
}
// Quitting: a save under way finishes, and every drawing that wasn't kept goes.
uint64_t hex_mac_quick_draw_close_all(void) {
    dispatch_group_wait(qd_writes(), dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5ull * NSEC_PER_SEC)));
    void (^shut)(void) = ^{ for (HexQuickDraw *q in g_qd_open.allObjects) [q shut]; };
    if (NSThread.isMainThread) shut(); else dispatch_async(dispatch_get_main_queue(), shut);
    return 1;
}

#endif
