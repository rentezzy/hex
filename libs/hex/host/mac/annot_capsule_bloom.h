// Corner bloom: the wave behind the recording island's controls (annot_capsule_view.h). The dictation HUD's dots
// cover the whole dark plate, and rings bloom out of its top-left corner along a curve that falls to the
// bottom-right one, reaching farther as the voice grows. Pure C on synthetic time, down to the pixels.
#ifndef HEX_ANNOT_CAPSULE_BLOOM_H
#define HEX_ANNOT_CAPSULE_BLOOM_H

#include "hex_glass_tokens.h"
#include <CoreGraphics/CoreGraphics.h>
#include <stdlib.h>

enum { AC_BLOOM_DOTS = 1024 };
static const double AC_BLOOM_PITCH = 2.6, AC_BLOOM_RINGS = 3.0, AC_BLOOM_SPEED = 1.1, AC_BLOOM_GAIN = 1.35;
static const double AC_BLOOM_OPACITY = 0.70; // so the icons stay crisp at full voice
static const double AC_BLOOM_TINT = 0.45;    // how far the HUD's warm dots lean toward the recording's coral
static const double AC_BLOOM_IDLE = 1.0 / 30.0; // seconds between pictures while nobody speaks

typedef struct { double w, h, pitch; int cols, rows; } AcBloomField;
typedef struct { double light, fresh; } AcBloomDot;

static inline double ac_bloom_size(double v, double least) { return isfinite(v) && v > least ? fmin(v, 4096.0) : least; }
// An island caught mid-entry can be almost nothing, so the field keeps room for a few dots and never divides by
// zero. A wide one spreads its dots instead of cropping the field, so the bloom still starts in its corner.
static inline AcBloomField ac_bloom_fit(double w, double h) {
    AcBloomField f = { ac_bloom_size(w, 4.0 * AC_BLOOM_PITCH), ac_bloom_size(h, 4.0 * AC_BLOOM_PITCH), 0.0, 0, 0 };
    f.pitch = fmax(AC_BLOOM_PITCH, sqrt(f.w * f.h / AC_BLOOM_DOTS));
    f.rows = (int)fmin(fmax(floor(f.h / f.pitch), 2.0), AC_BLOOM_DOTS / 2);
    f.cols = (int)fmin(fmax(floor(f.w / f.pitch), 2.0), AC_BLOOM_DOTS / f.rows);
    return f;
}
static inline double ac_bloom_curve(double u) { return 1.0 - pow(1.0 - hg_unit(u), 1.8); }
static inline double ac_bloom_gauss(double x, double width) { double k = x / fmax(width, 1e-3); return exp(-k * k); }
// The rings' clock wraps on one ring's travel, so a long recording keeps its phase exact.
static inline double ac_bloom_phase(double sec) { return isfinite(sec) && sec > 0.0 ? fmod(sec, 1.0 / AC_BLOOM_SPEED) : 0.0; }
// Brightness, and freshness (the hot core), at (u, v), from 0 at the top left to 1, of a plate `aspect` times wider than tall.
static inline AcBloomDot ac_bloom_shade(double u, double v, double aspect, double t, double level) {
    level = isfinite(level) ? hg_unit(level) : 0.0;
    double lean = 1.8 * pow(1.0 - hg_unit(u), 0.8) / aspect;
    double across = (v - ac_bloom_curve(u)) / sqrt(1.0 + lean * lean);
    double r = sqrt(u * u + v * v) / M_SQRT2;
    double rings = pow(0.5 + 0.5 * cos(2.0 * M_PI * (r * AC_BLOOM_RINGS - t * AC_BLOOM_SPEED)), 6.0);
    double fan = ac_bloom_gauss(across, 0.55 + 0.35 * level);
    double light = rings * exp(-r * (1.8 - 1.4 * level)) * fan * (0.80 + 0.40 * level) + 0.12 * ac_bloom_gauss(across, 0.05);
    return (AcBloomDot){ light, rings * fan * level };
}
static inline AcBloomDot ac_bloom_dot(const AcBloomField *f, int i, int j, double t, double level) {
    static const double bayer[4][4] = { { 0, 8, 2, 10 }, { 12, 4, 14, 6 }, { 3, 11, 1, 9 }, { 15, 7, 13, 5 } };
    double x = (i - (f->cols - 1) * 0.5) * f->pitch, y = (j - (f->rows - 1) * 0.5) * f->pitch;
    AcBloomDot d = ac_bloom_shade(hg_unit(x / f->w + 0.5), hg_unit(y / f->h + 0.5), f->w / f->h, t, level);
    double grain = 0.72 + 0.28 * (bayer[j % 4][i % 4] + 0.5) / 16.0;
    return (AcBloomDot){ hg_unit(d.light * AC_BLOOM_GAIN * grain), hg_unit(d.fresh) };
}
static inline double ac_bloom_step(double a, double b, double x) { return hg_ease((x - a) / (b - a)); }

static inline void ac_bloom_free(void *px, const void *data, size_t n) { (void)data; (void)n; free(px); }
// The field over an island `w` by `h` points, at `dpp` pixels a point. Only the dictation HUD's soft edge trims
// the dots: they run to the walls, and the island's own clip cuts the corners.
static inline CGImageRef ac_bloom_image(double w, double h, double dpp, double t, double level) CF_RETURNS_RETAINED;
static inline CGImageRef ac_bloom_image(double w, double h, double dpp, double t, double level) {
    static const double warm[3] = { 0.86, 0.83, 0.77 }, warmCore[3] = { 0.98, 0.96, 0.92 };
    static const double coral[3] = { 1.0, 0.38, 0.31 }, coralCore[3] = { 1.0, 0.66, 0.60 };
    AcBloomField f = ac_bloom_fit(w, h);
    dpp = isfinite(dpp) ? fmin(fmax(dpp, 1.0), 4.0) : 2.0;
    int pw = (int)ceil(f.w * dpp), ph = (int)ceil(f.h * dpp);
    uint8_t *px = (uint8_t *)calloc((size_t)ph, (size_t)pw * 4);
    if (!px) return NULL;
    double hw = f.w * 0.5, hh = f.h * 0.5, rad = fmin(hw, hh), aa = 0.75 / dpp;
    for (int j = 0; j < f.rows; j++) for (int i = 0; i < f.cols; i++) {
        double x = (i - (f.cols - 1) * 0.5) * f.pitch, y = (j - (f.rows - 1) * 0.5) * f.pitch;
        double qx = fabs(x) - hw + rad, qy = fabs(y) - hh + rad;
        double inside = rad - hypot(fmax(qx, 0.0), fmax(qy, 0.0)) - fmin(fmax(qx, qy), 0.0);
        double mask = ac_bloom_step(1.4, 4.6, inside);
        if (mask <= 0.0) continue;
        AcBloomDot d = ac_bloom_dot(&f, i, j, t, level);
        double alpha = 0.96 * pow(fmax(d.light, 1e-5), 0.9 * (1.4 - 0.4 * d.fresh)) * mask * AC_BLOOM_OPACITY;
        if (alpha < 0.004) continue;
        double lit = ac_bloom_step(0.03, 0.2, d.light);
        double dot = (0.25 + 0.17 * pow(d.light, 0.6)) * (1.0 + (0.18 * d.fresh - 0.18) * lit) * f.pitch;
        double core = fmin(d.light * d.light * 1.1, 0.9) * (0.3 + 0.7 * d.fresh), rgb[3];
        for (int k = 0; k < 3; k++) {
            double base = warm[k] + (coral[k] - warm[k]) * AC_BLOOM_TINT, hot = warmCore[k] + (coralCore[k] - warmCore[k]) * AC_BLOOM_TINT;
            rgb[k] = base + (hot - base) * core;
        }
        double cx = (x + hw) * dpp, cy = (y + hh) * dpp, reach = (dot + aa) * dpp;
        int x0 = (int)fmax(0.0, floor(cx - reach)), x1 = (int)fmin(pw - 1.0, ceil(cx + reach));
        int y0 = (int)fmax(0.0, floor(cy - reach)), y1 = (int)fmin(ph - 1.0, ceil(cy + reach));
        for (int yy = y0; yy <= y1; yy++) for (int xx = x0; xx <= x1; xx++) {
            double away = hypot(xx + 0.5 - cx, yy + 0.5 - cy) / dpp - dot;
            double a = alpha * (1.0 - ac_bloom_step(-aa, aa, away));
            if (a <= 0.0) continue;
            uint8_t *p = px + ((size_t)yy * (size_t)pw + (size_t)xx) * 4;
            for (int k = 0; k < 3; k++) p[k] = (uint8_t)lrint(fmin(255.0, rgb[k] * a * 255.0 + p[k] * (1.0 - a)));
            p[3] = (uint8_t)lrint(fmin(255.0, a * 255.0 + p[3] * (1.0 - a)));
        }
    }
    size_t row = (size_t)pw * 4;
    CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGDataProviderRef data = CGDataProviderCreateWithData(px, px, row * (size_t)ph, ac_bloom_free);
    CGImageRef img = data ? CGImageCreate((size_t)pw, (size_t)ph, 8, 32, row, cs, (CGBitmapInfo)kCGImageAlphaPremultipliedLast, data, NULL, true, kCGRenderingIntentDefault) : NULL;
    if (data) CGDataProviderRelease(data);
    else free(px);
    CGColorSpaceRelease(cs);
    return img;
}

#endif
