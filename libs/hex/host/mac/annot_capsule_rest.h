// Where the Annotate capsule rests and how tall it is: the dictation HUD's own edge, height and gap. It takes hold the
// next time the capsule opens, so a recording in progress keeps its place. Included only by annot_overlay_mac.m.
typedef struct { uint64_t edge; double height, gap; } AnnotRest; // edge: 0 top, 1 bottom, 2 by default (under a notch, else bottom)
static AnnotRest g_annot_rest = { 2, 28.0, 24.0 };
static NSHashTable<HexAnnotController *> *g_annot_built = nil; // every controller that has had a capsule and still lives
static void annot_note_built(HexAnnotController *c) {
    if (!g_annot_built) g_annot_built = [NSHashTable weakObjectsHashTable];
    [g_annot_built addObject:c];
}
static BOOL annot_edge_up(uint64_t edge, BOOL notch) { return edge == 1 || (edge == 2 && !notch); }
// Read once for each capsule: a screen with a camera housing keeps the default HUD, and so the capsule, up there.
static BOOL annot_rests_up(NSScreen *s) {
    return annot_edge_up(g_annot_rest.edge, s.safeAreaInsets.top > 0.0 && s.auxiliaryTopLeftArea.size.width > 0.0);
}
// The top edge, on screen, of a pill in a panel at `f`.
static CGFloat annot_pill_top(HexAnnotCapsuleView *cv, NSRect f) {
    return (cv->up ? NSMinY(f) + AC_PAD_BOT + AC_H : NSMaxY(f) - AC_PAD_TOP) - cv->stage.dy.x;
}
