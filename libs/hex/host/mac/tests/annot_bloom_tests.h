// Headless tests for the recording island's corner bloom, and for the island over the Dock, where it opens upward.
// HEX_ANNOT_PREVIEW=<folder> also writes pictures of both. No window opens.
#ifndef HEX_ANNOT_BLOOM_TESTS_H
#define HEX_ANNOT_BLOOM_TESTS_H

static double bloom_peak(double u, double v, double level) {
    double most = 0.0;
    for (int k = 0; k < 12; k++) most = fmax(most, ac_bloom_shade(u, v, 3.4, k / 12.0, level).light);
    return most;
}
static double speak(HexAnnotCapsuleView *cv, double secs, double loud) {
    for (int i = 0; i < (int)(secs * 120.0); i++) {
        double t = i / 120.0;
        hg_meter_feed(&cv->meter, loud * pow(sqrt(fabs(sin(t * 13.0)) * fabs(cos(t * 2.8))), 3.0) + 0.0005);
        run(cv, FRAME);
    }
    return cv->meter.voice.level;
}
static HexAnnotCapsuleView *upward(NSInteger mode) {
    HexAnnotCapsuleView *cv = make_capsule();
    cv->up = YES;
    ac_stage_enter(&cv->stage);
    set_mode(cv, mode, NO);
    run(cv, 1.2);
    return cv;
}

static void test_bloom_follows_the_corner_curve(void) {
    // Light runs along the curve out of the top-left corner, and a voice carries it farther to the bottom-right.
    assert(bloom_peak(0.1, ac_bloom_curve(0.1), 0.0) > 4.0 * bloom_peak(0.1, 0.95, 0.0));
    assert(bloom_peak(0.9, ac_bloom_curve(0.9), 1.0) > 1.5 * bloom_peak(0.9, ac_bloom_curve(0.9), 0.0));
    // A wide island spreads its dots instead of cropping them, to both walls.
    AcBloomField wide = ac_bloom_fit(380.0, 44.0);
    assert(wide.cols * wide.rows <= AC_BLOOM_DOTS && wide.pitch > AC_BLOOM_PITCH && (wide.cols - 1) * wide.pitch > 380.0 - 2.0 * wide.pitch);
    assert(ac_bloom_phase(36000.25) < 1.0 / AC_BLOOM_SPEED && ac_bloom_phase(-1.0) == 0.0);
}
static void test_bloom_is_finite_at_any_size(void) {
    const double sizes[] = { 0.0, -30.0, 0.4, 3.0, 44.0, 560.0, 1e9, NAN, INFINITY }, levels[] = { 0.0, 1.0, -2.0, 7.0, NAN };
    for (int a = 0; a < 9; a++) for (int b = 0; b < 9; b++) {
        AcBloomField f = ac_bloom_fit(sizes[a], sizes[b]);
        assert(f.cols >= 2 && f.rows >= 2 && f.cols * f.rows <= AC_BLOOM_DOTS && isfinite(f.w) && f.w > 0.0 && isfinite(f.pitch));
        for (int l = 0; l < 5; l++) {
            AcBloomDot d = ac_bloom_dot(&f, f.cols - 1, f.rows - 1, 0.3, levels[l]);
            assert(d.light >= 0.0 && d.light <= 1.0 && d.fresh >= 0.0 && d.fresh <= 1.0);
        }
    }
    CGImageRef tiny = ac_bloom_image(0.0, 0.0, 2.0, 0.0, 1.0);
    assert(tiny != NULL);
    CGImageRelease(tiny);
    // And on an island caught anywhere in its entrance.
    HexAnnotCapsuleView *cv = make_capsule();
    ac_stage_enter(&cv->stage);
    set_mode(cv, AC_REC, NO);
    cv->stage.w = hg_from(0.0, 126.0);
    for (int i = 0; i < 40; i++) {
        run(cv, FRAME);
        assert(isfinite(cv->bloom.frame.size.width) && (cv->bloomOn.x == 0.0 || cv->bloom.contents != nil));
        assert(CGSizeEqualToSize(cv->bloom.frame.size, [cv shellRect].size)); // from wall to wall, all the way
    }
}
static void test_bloom_plays_only_while_recording(void) {
    HexAnnotCapsuleView *cv = shown(AC_REC);
    assert(cv->bloom.opacity == 1.0f && [cv elem:AC_EL_ORB] == nil && cv->groups[0]->elems.count == 3);
    assert(cv->shell->ink.sublayers.firstObject == cv->bloom); // behind every control
    // Silence draws at most 30 pictures a second, speech one a frame.
    int quiet = 0, loud = 0;
    id was = cv->bloom.contents;
    for (int i = 0; i < 120; i++) { run(cv, FRAME); quiet += cv->bloom.contents != was; was = cv->bloom.contents; }
    assert(quiet >= 24 && quiet <= 31);
    speak(cv, 0.4, 0.12);
    assert(cv->meter.voice.level > 0.2);
    for (int i = 0; i < 30; i++) { hg_meter_feed(&cv->meter, 0.02 + 0.002 * i); run(cv, FRAME); loud += cv->bloom.contents != was; was = cv->bloom.contents; }
    assert(loud >= 28);
    // It fades with the recording and leaves nothing behind.
    set_mode(cv, AC_PROCESSING, YES);
    run(cv, 0.05);
    assert(cv->bloom.opacity > 0.0f && cv->bloom.opacity < 1.0f);
    run(cv, 0.6);
    assert(cv->bloom.opacity == 0.0f && cv->bloom.contents == nil && run(cv, FRAME) == AC_FRAMES_NONE);

    // Reduce Motion holds the rings: the picture changes with the voice alone.
    cv = make_capsule();
    cv->stage.reduced = true;
    ac_stage_enter(&cv->stage);
    set_mode(cv, AC_REC, NO);
    run(cv, 1.0);
    was = cv->bloom.contents;
    assert(was != nil && run(cv, 1.0) == AC_FRAMES_NONE && cv->bloom.contents == was);
    speak(cv, 0.3, 0.12);
    assert(cv->bloom.contents != was);
}
static void test_a_red_dot_stands_in_without_a_microphone(void) {
    HexAnnotController *c = [[HexAnnotController alloc] init];
    HexAnnotCapsuleView *cv = c->capView = shown(AC_REC);
    c->recActive = YES;
    c->capsulePanel = nil;
    double w = cv->stage.w.x;
    [c applyMic:-1.0f];
    assert(cv->deaf && cv->meter.in == 0.0);
    lay(cv, YES);
    run(cv, 0.8);
    assert([cv elem:AC_EL_ORB] != nil && cv->bloom.contents == nil && cv->stage.w.x > w);
    [c applyMic:0.02f];
    assert(!cv->deaf && cv->meter.in > 0.0);
    c->recActive = NO;
}
static void test_the_edge_follows_the_dictation_hud(void) {
    assert(!annot_edge_up(0, NO) && !annot_edge_up(0, YES)); // top
    assert(annot_edge_up(1, NO) && annot_edge_up(1, YES));   // bottom
    assert(annot_edge_up(2, NO) && !annot_edge_up(2, YES));  // unset: under a camera housing, else over the Dock
    assert(hex_mac_annot_capsule_set_rest(1, 30.0, 40.0) == 1 && g_annot_rest.edge == 1 && g_annot_rest.height == 30.0 && g_annot_rest.gap == 40.0);
    assert(hex_mac_annot_capsule_set_rest(3, 28.0, 24.0) == 0 && g_annot_rest.edge == 1 && AC_H == 28.0); // the one on screen keeps its size
    assert(hex_mac_annot_capsule_set_rest(2, 28.0, 24.0) == 1);
}
// A press that turned into something else must not move the next recording's island.
static void test_a_press_ends_with_its_state(void) {
    HexAnnotCapsuleView *cv = shown(AC_REC);
    cv->down = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil eventNumber:0 clickCount:1 pressure:1.0];
    [cv press:AC_HIT_NONE];
    assert(cv->down == nil && cv->pressed == AC_HIT_NONE);
    // With no gap asked for, the pill rests on the Dock's edge as the dictation HUD does.
    AnnotRest was = g_annot_rest;
    g_annot_rest.gap = 0.0;
    NSRect area = NSMakeRect(0, 70, 1440, 800);
    AcPlace at = annot_place_way(area, 720.0, NSMinY(area) + AC_H, 120.0, 0.0, NO, YES);
    assert(NSMinY(at.frame) + AC_PAD_BOT == NSMinY(area));
    g_annot_rest = was;
    // The springs are shared: 44 pt capsules elsewhere (the meeting bar, Windows) keep their own sizes.
    AcStage big;
    ac_stage_init(&big, 44.0);
    big.w = hg_at(300.0);
    ac_stage_leave(&big);
    assert(big.w.to == AC_DROP_W && ac_seed(100.0) == 44.0);
}
// Recording or not, the pill is as tall as the dictation HUD at each height that can be (src/scope_view.blood), and the
// controls stand as far from its ends as from one another.
static void test_it_matches_the_dictation_hud(void) {
    const double heights[] = { 26.0, 28.0, 30.0 };
    for (int i = 0; i < 3; i++) {
        ac_set_height(heights[i]);
        for (NSInteger m = AC_REC; m <= AC_ERROR; m++) {
            HexAnnotCapsuleView *cv = shown(m);
            assert([cv shellRect].size.height == heights[i] && cv->shell->radius == heights[i] * 0.5);
        }
        for (int state = 0; state < 4; state++) {
            HexAnnotCapsuleView *cv = shown(AC_REC);
            cv->deaf = (state & 1) != 0;
            cv->confirmDiscard = (state & 2) != 0;
            lay(cv, NO);
            run(cv, 1.0);
            NSRect glass = [cv shellRect];
            CGFloat from = NSMinX(glass);
            for (HexAnnotElem *e in cv->groups[0]->elems) {
                NSRect r = [cv rectOf:e];
                assert(fabs(NSMinX(r) - from - AC_REC_GAP) <= 1.0 && near(NSMinY(r) - NSMinY(glass), AC_INSET) && near(NSMaxY(glass) - NSMaxY(r), AC_INSET));
                from = NSMaxX(r);
            }
            assert(fabs(NSMaxX(glass) - from - AC_REC_GAP) <= 1.0);
        }
    }
    ac_set_height(28.0);
}
static void test_over_the_dock_the_island_opens_upward(void) {
    HexAnnotCapsuleView *cv = upward(AC_SAVED);
    HexAnnotPickerState *pk = cv->picker;
    CGFloat foot = NSMaxY(cv.bounds) - AC_PAD_BOT, last = AC_H;
    assert(near(NSMaxY([cv shellRect]), foot));
    NSRect send = [cv rectOf:[cv elem:AC_HIT_SEND]];
    open_list(cv, YES);
    for (int i = 0; i < 100; i++) {
        run(cv, FRAME);
        NSRect p = [cv shellRect];
        assert(near(NSMaxY(p), foot) && near(NSMinY([cv rectOf:[cv elem:AC_HIT_SEND]]), NSMinY(send))); // the pill holds still
        if (i < 12) assert(p.size.height > last);
        last = p.size.height;
    }
    // The list nests in the glass's top corners, and its last row keeps the usual gap to the pill's controls.
    NSRect glass = [cv shellRect];
    CGFloat x0 = NSMidX(glass) - cv->sheetW * 0.5, y0 = NSMinY(glass) + AC_INSET;
    assert(near([cv sheetY:cv->stage.h.x - AC_H] + AC_H + (cv->stage.h.x - AC_H) - AC_H, AC_INSET));
    assert_nested(glass, AC_R, NSOffsetRect(pk->searchR, x0, y0), AC_CHIP_R, TL | TR);
    NSRect always = NSOffsetRect(pk->alwaysR, x0, y0);
    assert(near(NSMinY([cv rectOf:[cv elem:AC_HIT_SEND]]) - NSMaxY(always), AC_INSET));
    // And everything is hit where it is drawn.
    assert([cv hitAt:mid(always)] == AC_HIT_ALWAYS_TOGGLE && [cv hitAt:mid(NSOffsetRect(pk->searchR, x0, y0))] == AC_HIT_SEARCH);
    assert([cv hitAt:mid(NSOffsetRect(pk->slots[1].rect, x0, y0))] == AC_HIT_ROW && [cv hitAt:mid([cv rectOf:[cv elem:AC_HIT_SEND]])] == AC_HIT_SEND);
    assert([cv hitAt:NSMakePoint(NSMidX(glass), NSMinY(glass) - 1.0)] == AC_HIT_NONE && [cv hitAt:NSMakePoint(NSMidX(glass), foot + 1.0)] == AC_HIT_NONE);
    Shot s = shoot(cv);
    assert(px(s, NSMidX(glass), NSMinY(glass) + 40.0).a > 200 && px(s, NSMidX(glass), foot + 50.0).a < 20);
    free(s.buf);
    open_list(cv, NO);
    double least = 1e9;
    for (int i = 0; i < 100; i++) { run(cv, FRAME); least = fmin(least, cv->stage.h.x); }
    assert(least == AC_H && near(NSMaxY([cv shellRect]), foot));
    // It comes up from the screen's edge, as it comes down from the menu bar.
    HexAnnotCapsuleView *in = make_capsule();
    in->up = YES;
    ac_stage_enter(&in->stage);
    set_mode(in, AC_REC, NO);
    assert(NSMidY([in shellRect]) > foot - AC_H * 0.5 + 8.0);
}
static void open_always(HexAnnotCapsuleView *cv) {
    [cv->alwaysPop loadFromParsed:annot_parse_sessions_tsv(@"#meta\tscope=example.com\tscope_kind=site\tundo_ms=12000\talways=1\n"
        @"#scope\tsite\texample.com\tThe whole site\t\t1\n#scope\tapp\tNotes\tAny window of this app\t\t0\n"
        @"#dest\tsession\tDocs\tThis session, always\t1\n#dest\tproject\tweb-app\tNewest session in ~/web-app\t0\n")];
    cv->alwaysState = 1;
    cv->alwaysOpen = cv->sheetIsAlways = YES;
    [cv->alwaysPop resetForOpenWithState:1];
    cv->alwaysPop->open.to = 1.0;
    lay(cv, YES);
    run(cv, 1.2);
}
static void test_always_opens_upward_too(void) {
    HexAnnotCapsuleView *cv = upward(AC_SENT);
    open_always(cv);
    NSRect glass = [cv shellRect];
    CGFloat x0 = NSMidX(glass) - cv->sheetW * 0.5, y0 = NSMinY(glass);
    assert(glass.size.height == AC_H + cv->alwaysPop->cachedH && near(NSMaxY(glass), NSMaxY(cv.bounds) - AC_PAD_BOT));
    assert([cv hitAt:mid(NSOffsetRect(cv->alwaysPop->scopeR[1], x0, y0))] == AC_HIT_ALWAYS_SCOPE + 1);
    assert([cv hitAt:mid(NSOffsetRect(cv->alwaysPop->saveBtnR, x0, y0))] == AC_HIT_ALWAYS_SAVE);
    assert([cv hitAt:mid([cv rectOf:[cv elem:AC_HIT_ALWAYS_POST]])] == AC_HIT_ALWAYS_POST);
}

static void preview(NSString *folder, NSString *name, HexAnnotCapsuleView *cv, uint32_t desktop) {
    Shot s = shoot(cv);
    CGContextRef in = CGBitmapContextCreate(s.buf, s.w, s.h, 8, s.w * 4, srgb(), (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGContextSetBlendMode(in, kCGBlendModeDestinationOver);
    CGContextSetFillColorWithColor(in, hg_rgba(desktop, 1.0).CGColor);
    CGContextFillRect(in, CGRectMake(0, 0, s.w, s.h));
    CGImageRef all = CGBitmapContextCreateImage(in);
    NSRect r = NSIntersectionRect(NSInsetRect([cv shellRect], -40.0, -34.0), cv.bounds);
    CGImageRef cut = CGImageCreateWithImageInRect(all, CGRectMake(floor(r.origin.x * 2.0), floor(r.origin.y * 2.0), ceil(r.size.width * 2.0), ceil(r.size.height * 2.0)));
    NSURL *to = [NSURL fileURLWithPath:[folder stringByAppendingPathComponent:[name stringByAppendingString:@".png"]]];
    CGImageDestinationRef out = CGImageDestinationCreateWithURL((__bridge CFURLRef)to, CFSTR("public.png"), 1, NULL);
    assert(out);
    CGImageDestinationAddImage(out, cut, NULL);
    assert(CGImageDestinationFinalize(out));
    CFRelease(out);
    CGImageRelease(cut);
    CGImageRelease(all);
    CGContextRelease(in);
    free(s.buf);
}
static void write_previews(void) {
    const char *to = getenv("HEX_ANNOT_PREVIEW");
    if (!to || !*to) return;
    NSString *dir = @(to);
    for (int light = 0; light < 2; light++) {
        uint32_t desk = light ? 0xEDEDED : 0x3A3A3A;
        NSString *t = light ? @"light" : @"dark";
        HexAnnotCapsuleView *cv = shown(AC_REC);
        preview(dir, [@"annot-hud-silent-" stringByAppendingString:t], cv, desk);
        speak(cv, 1.32, 0.14);
        preview(dir, [@"annot-hud-voice-" stringByAppendingString:t], cv, desk);
        ac_pen_aim(&cv->pen, (AcPenState){ .held = true });
        speak(cv, 0.5, 0.14);
        preview(dir, [@"annot-hud-drawing-" stringByAppendingString:t], cv, desk);
        cv->confirmDiscard = YES;
        lay(cv, YES);
        speak(cv, 1.32, 0.14);
        preview(dir, [@"annot-hud-discard-" stringByAppendingString:t], cv, desk);
        cv = upward(AC_SAVED);
        open_list(cv, YES);
        run(cv, 1.2);
        preview(dir, [@"annot-hud-list-up-" stringByAppendingString:t], cv, desk);
        cv = upward(AC_SENT);
        open_always(cv);
        preview(dir, [@"annot-hud-always-up-" stringByAppendingString:t], cv, desk);
    }
    HexAnnotCapsuleView *cv = shown(AC_REC);
    cv->deaf = YES;
    lay(cv, YES);
    run(cv, 1.0);
    preview(dir, @"annot-hud-no-mic-dark", cv, 0x3A3A3A);
}
#endif
