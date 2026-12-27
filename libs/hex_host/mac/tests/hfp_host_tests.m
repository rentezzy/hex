// hfp_mac.m without hardware: every CoreAudio call it could make aborts here, so these tests also
// prove that a process without an app bundle never reaches a device.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreAudio/CoreAudio.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

void hex_mac_wake_ui(void) {}

__attribute__((noreturn)) static OSStatus reached_hardware(void) {
    fputs("hfp_host_tests: reached CoreAudio\n", stderr);
    abort();
}

#define AudioObjectGetPropertyData(...)              reached_hardware()
#define AudioObjectGetPropertyDataSize(...)          reached_hardware()
#define AudioObjectSetPropertyData(...)              reached_hardware()
#define AudioObjectIsPropertySettable(...)           reached_hardware()
#define AudioObjectAddPropertyListenerBlock(...)     reached_hardware()
#define AudioDeviceCreateIOProcID(...)               reached_hardware()
#define AudioDeviceDestroyIOProcID(...)              reached_hardware()
#define AudioDeviceStart(...)                        reached_hardware()
#define AudioDeviceStop(...)                         reached_hardware()
#define CGEventSourceSecondsSinceLastEventType(...)  ((double)reached_hardware())
#pragma clang diagnostic ignored "-Wunused-parameter"
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wunused-but-set-variable"
#pragma clang diagnostic ignored "-Wunused-function"
#import "../hfp_mac.m"

static void test_only_an_app_bundle_may_arm(void) {
    assert(hfp_bundle_may_arm(@"anomaly.hex", @"/Applications/Hex.app"));
    assert(!hfp_bundle_may_arm(nil, @"/Applications/Hex.app"));
    assert(!hfp_bundle_may_arm(@"", @"/Applications/Hex.app"));
    assert(!hfp_bundle_may_arm(@"anomaly.hex", @"/tmp/tests"));
    assert(hex_mac_hfp_arm() == 0 && !hfp_armed());
}

static void test_everything_is_inert_unarmed(void) {
    const uint8_t uid[] = "pods";
    uint64_t words[8] = { 9, 9, 9, 9, 9, 9, 9, 9 };
    float levels[2] = { 0 };
    assert(hex_mac_hfp_resolve(uid, 4, words, 8) == 0 && words[0] == 0 && words[2] == 0);
    assert(hex_mac_hfp_resolve(NULL, 0, words, 8) == 0);
    assert(hex_mac_hfp_probe(1, 2, words, 8) == 0 && words[0] == 0 && words[6] == 0);
    assert(hex_mac_hfp_recorders(1, words, 8) == 0);
    assert(hex_mac_hfp_own_output_running() == 0 && hex_mac_hfp_any_blocked() == 0);
    assert(hex_mac_hfp_set_format(2, 1) == 0 && hex_mac_hfp_set_format(2, 0) == 0);
    assert(hex_mac_hfp_keeper_start(1) == 0 && hex_mac_hfp_keeper_stop(1) == 0 && hex_mac_hfp_keeper_running(1) == 0);
    assert(hex_mac_hfp_volume_read(2, words, 2, levels, 2) == 0 && hex_mac_hfp_volume_write(2, 1, 0.5f) == 0);
    assert(hex_mac_hfp_user_idle_ms() == 0 && hex_mac_hfp_away() == 0);
    assert(hex_mac_hfp_busy() == 0 && hex_mac_hfp_format_ok(2) == 1);
    assert(hex_mac_hfp_resolve(uid, 4, NULL, 0) == 0 && hex_mac_hfp_probe(1, 2, words, 3) == 0);
}

static void test_a_refused_write_counts_only_for_its_own_output(void) {
    hfp_note_format(7, false);
    assert(hex_mac_hfp_format_ok(7) == 0 && hex_mac_hfp_format_ok(8) == 1 && hex_mac_hfp_format_ok(0) == 1);
    hfp_note_format(8, true);
    assert(hex_mac_hfp_format_ok(7) == 0);
    hfp_note_format(7, true);
    assert(hex_mac_hfp_format_ok(7) == 1);
    for (AudioObjectID o = 20; o < 30; o++) hfp_note_format(o, false); // more than fit
    for (AudioObjectID o = 20; o < 30; o++) hfp_note_format(o, true);
    for (AudioObjectID o = 20; o < 30; o++) assert(hex_mac_hfp_format_ok(o) == 1);
}

static void test_keeper_stream_usage_is_all_off(void) {
    _Alignas(AudioHardwareIOProcStreamUsage) uint8_t buf[64];
    memset(buf, 0xff, sizeof(buf));
    size_t n = hfp_stream_usage_off(buf, sizeof(buf), (AudioDeviceIOProcID)hfp_silent_io, 3);
    assert(n == offsetof(AudioHardwareIOProcStreamUsage, mStreamIsOn) + 12u);
    AudioHardwareIOProcStreamUsage *usage = (AudioHardwareIOProcStreamUsage *)buf;
    assert(usage->mIOProc == (void *)hfp_silent_io && usage->mNumberStreams == 3);
    const UInt32 *on = (const UInt32 *)(const void *)(buf + offsetof(AudioHardwareIOProcStreamUsage, mStreamIsOn));
    for (int i = 0; i < 3; i++) assert(on[i] == 0);
    assert(buf[n] == 0xff);
    assert(hfp_stream_usage_off(buf, 16, (AudioDeviceIOProcID)hfp_silent_io, 3) == 0);
}

int main(void) {
    @autoreleasepool {
        test_only_an_app_bundle_may_arm();
        test_everything_is_inert_unarmed();
        test_a_refused_write_counts_only_for_its_own_output();
        test_keeper_stream_usage_is_all_off();
        puts("hfp_host_tests: ok");
    }
    return 0;
}
