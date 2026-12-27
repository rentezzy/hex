// How a screenshot reaches quick draw: the capture leaves its picture and its encoded file here for the next open.
#ifndef HEX_SHOT_QUICK_DRAW_HOLD_H
#define HEX_SHOT_QUICK_DRAW_HOLD_H

#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>

void hex_mac_quick_draw_hold(CGImageRef image, NSData *file, BOOL jpeg, double quality, double dpi);

#endif
