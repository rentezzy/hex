// What the capture bar is told before it opens (the edge of the display the dictation HUD uses, and its pencil),
// where that puts it, and which windows it offers.
#ifndef HEX_SCREEN_PICKER_PREFS_H
#define HEX_SCREEN_PICKER_PREFS_H

#import "hex_host.h"
#import <AppKit/AppKit.h>
#import <stdatomic.h>
#import <unistd.h>

enum { HEX_PICKER_EDGE_AUTO = 0, HEX_PICKER_EDGE_TOP = 1, HEX_PICKER_EDGE_BOTTOM = 2 };
#define HEX_PICKER_FLAG_DRAW 8u // with a confirmed pick: open quick draw on the shot, or start the recording drawing
static const CGFloat HEX_PICKER_BAR_TOP = 64.0, HEX_PICKER_BAR_GAP = 12.0; // the gap is the dictation HUD's

static atomic_uint_fast64_t g_picker_edge = HEX_PICKER_EDGE_AUTO;
static atomic_uint_fast64_t g_picker_pencil = 0; // 0 = never told, 1 = off, 2 = on

uint64_t hex_mac_picker_prefs(uint64_t edge, uint64_t pencil) {
    atomic_store_explicit(&g_picker_edge, edge <= HEX_PICKER_EDGE_BOTTOM ? edge : HEX_PICKER_EDGE_AUTO, memory_order_release);
    atomic_store_explicit(&g_picker_pencil, pencil ? 2u : 1u, memory_order_release);
    return 1;
}
uint64_t hex_mac_picker_pencil(void) { return atomic_load_explicit(&g_picker_pencil, memory_order_acquire); }
static inline void hex_picker_flip_pencil(void) {
    atomic_store_explicit(&g_picker_pencil, hex_mac_picker_pencil() == 2u ? 1u : 2u, memory_order_release);
}

// With no position chosen the HUD sits under a notch, and over the Dock on a display without one.
static inline BOOL hex_picker_bar_on_bottom(uint64_t edge, BOOL notch) {
    return edge == HEX_PICKER_EDGE_BOTTOM || (edge == HEX_PICKER_EDGE_AUTO && !notch);
}
// The bar's lower edge from the bottom of its display, clear of the Dock or the menu bar. `frame` and `visible` are the screen's.
static inline CGFloat hex_picker_bar_y(NSRect frame, NSRect visible, CGFloat tall, BOOL bottom) {
    CGFloat under = NSMaxY(visible) - NSMinY(frame) - HEX_PICKER_BAR_GAP - tall;
    if (!bottom) return floor(MIN(NSHeight(frame) - HEX_PICKER_BAR_TOP - tall, under));
    return ceil(MAX(0.0, MIN(NSMinY(visible) - NSMinY(frame) + HEX_PICKER_BAR_GAP, under)));
}

static inline double ph_main(void) { return (double)CGDisplayBounds(CGMainDisplayID()).size.height; }
static inline CGRect cg_rect(NSRect r) { double h = ph_main(); return CGRectMake(r.origin.x, h - (r.origin.y + r.size.height), r.size.width, r.size.height); }
static inline NSRect appkit_rect(CGRect r) { double h = ph_main(); return NSMakeRect(r.origin.x, h - (r.origin.y + r.size.height), r.size.width, r.size.height); }
static inline uint64_t display_id(NSScreen *s) { NSNumber *n = s.deviceDescription[@"NSScreenNumber"]; return n ? (uint64_t)n.unsignedIntValue : (uint64_t)CGMainDisplayID(); }
static inline NSPoint clamp_pt(NSPoint p, NSRect b) { return NSMakePoint(MAX(0.0, MIN(p.x, b.size.width)), MAX(0.0, MIN(p.y, b.size.height))); }

// None of Hex's own windows: its overlays cover the screen, and a picture of its own window is refused anyway.
static inline BOOL hex_picker_lists_window(NSDictionary *d, pid_t own) {
    NSNumber *pid = d[(__bridge NSString *)kCGWindowOwnerPID], *layer = d[(__bridge NSString *)kCGWindowLayer];
    NSNumber *alpha = d[(__bridge NSString *)kCGWindowAlpha];
    NSDictionary *bd = d[(__bridge NSString *)kCGWindowBounds];
    CGRect r;
    if ((pid && pid.intValue == own) || (layer && layer.intValue != 0)) return NO;
    if ((alpha && alpha.doubleValue <= 0.01) || !d[(__bridge NSString *)kCGWindowNumber]) return NO;
    if (!bd || !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bd, &r)) return NO;
    return r.size.width >= 4.0 && r.size.height >= 4.0;
}
static inline NSArray<NSDictionary *> *copy_windows(void) {
    CFArrayRef cf = CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID);
    if (!cf) return @[];
    NSArray *raw = CFBridgingRelease(cf);
    NSMutableArray<NSDictionary *> *out = [NSMutableArray array];
    for (NSDictionary *d in raw) if (hex_picker_lists_window(d, getpid())) [out addObject:d];
    return out;
}

static inline BOOL picker_space_unmodified(NSEvent *e) { return !e.isARepeat && (e.modifierFlags & (NSEventModifierFlagShift | NSEventModifierFlagControl | NSEventModifierFlagOption | NSEventModifierFlagCommand | NSEventModifierFlagFunction)) == 0; }
// D by itself, on any layout. The event tap reads it first; this is for when Hex may only listen.
static inline BOOL hex_picker_is_plain_d(NSEvent *e) {
    const NSEventModifierFlags held = NSEventModifierFlagShift | NSEventModifierFlagControl | NSEventModifierFlagOption | NSEventModifierFlagCommand | NSEventModifierFlagFunction;
    if (e.isARepeat || (e.modifierFlags & held) != 0) return NO;
    NSString *ch = e.charactersIgnoringModifiers.lowercaseString;
    return [ch isEqualToString:@"d"] || (e.keyCode == 2 && ch.length > 0 && [ch characterAtIndex:0] > 127);
}

#endif
