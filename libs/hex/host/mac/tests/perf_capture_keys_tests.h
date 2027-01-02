// The capture bar's D and the recording shortcut in the hotkey tap. Included only by perf_host_tests.m.
static void test_capture_keys(HexHotkey *h, uint8_t *plain, uint8_t *cmd, uint64_t l_cmd) {
    // D is asked about where this layout has it (Dvorak's is on H), and its plain QWERTY key is another letter.
    plain[4] = 2u; plain[2] = 14u;
    hk_store_layout_tables(plain, cmd);
    atomic_store_explicit(&g_test_intercept_open, true, memory_order_release);
    assert(!hk_check_picker_intercept(h, 1u, 2, 0u) && !hk_check_picker_intercept(h, 1u, 4, l_cmd));
    assert(hk_check_picker_intercept(h, 1u, 4, 0u) && atomic_load(&g_test_intercept_last_kc) == 2u);
    assert(hk_check_picker_intercept(h, 4u, 4, 0u) && hk_check_picker_intercept(h, 2u, 4, 0u) && !hk_check_picker_intercept(h, 2u, 4, 0u));
    atomic_store_explicit(&g_test_intercept_open, false, memory_order_release);
    // The shipped recording default, either Command with either Shift and 3, which macOS also uses for a screenshot.
    uint64_t cmd_shift_3 = (20uLL << 32) | (1uLL << 31) | 0xC3uLL | (1uLL << 25) | (1uLL << 28);
    for (int c = 0; c < 2; c++) for (int s = 6; s < 8; s++) assert(hk_chord_matches(20u, (1uLL << c) | (1uLL << s), cmd_shift_3));
    assert(!hk_chord_matches(20u, l_cmd, cmd_shift_3) && !hk_chord_matches(20u, l_cmd | (1uLL << 6) | (1uLL << 4), cmd_shift_3));
}
