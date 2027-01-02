// What the capture bar is told before it opens (the edge of the display the dictation HUD uses, and its pencil), and
// where that puts it.
#ifndef HEX_SCREEN_PICKER_PREFS_H
#define HEX_SCREEN_PICKER_PREFS_H

#import "hex_host.h"
#import <AppKit/AppKit.h>
#import <stdatomic.h>
#import <unistd.h>

enum { HEX_PICKER_EDGE_AUTO = 0, HEX_PICKER_EDGE_TOP = 1, HEX_PICKER_EDGE_BOTTOM = 2 };
#define HEX_PICKER_FLAG_DRAW 8u // with a confirmed pick: open quick draw on the shot, or start the recording drawing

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

#endif
