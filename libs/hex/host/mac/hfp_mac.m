// CoreAudio reads and writes for High-quality AirPods audio: BTAudioHALPlugin's private Stereo HFP
// selectors, the headset's paired output and volume, a silent zero-stream input keeper, and the
// sleep, lock, and user-idle signals. Facts and single writes only; every decision is made in
// src/bluetooth/*.blood.
//
// Everything is inert until hex_mac_hfp_arm() succeeds, and arming needs an app bundle. Test
// binaries have none, so they can never reach a device from here.
#import "hex_host.h"
#import "audio_processes.h"
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreAudio/CoreAudio.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <string.h>

enum {
    kHfpSupported = 'shsp', // UInt32: the headset supports Stereo HFP
    kHfpAllowed   = 'shal', // UInt32: macOS allows it now (0 beside some Bluetooth LE mice)
    kHfpFormat    = 'btfo', // CFDictionary: the requested format
    kHfpProfile   = 'avcp', // FourCC: the active profile, 'tacl' A2DP or 'tsco' call audio
    kVirtualMain  = 'vmvc',
};
#define HFP_VIRTUAL_MAIN_ELEMENT UINT32_MAX
#define HFP_KEEPER_CAP 4u
#define HFP_DEVICE_CAP 128u

typedef struct HfpKeeper {
    AudioObjectID       device;
    AudioDeviceIOProcID proc;
} HfpKeeper;

static atomic_bool          g_hfp_armed = false;
static atomic_uint_fast64_t g_hfp_gen = 1u;
static atomic_uint_fast64_t g_hfp_busy = 0u;
static atomic_bool          g_hfp_display_asleep = false;
static atomic_bool          g_hfp_system_asleep = false;
static atomic_bool          g_hfp_locked = false;
static pthread_mutex_t      g_hfp_keeper_mu = PTHREAD_MUTEX_INITIALIZER;
static HfpKeeper            g_hfp_keepers[HFP_KEEPER_CAP];
static pthread_mutex_t      g_hfp_format_mu = PTHREAD_MUTEX_INITIALIZER;
static AudioObjectID        g_hfp_refused[HFP_KEEPER_CAP]; // outputs whose last format write failed

static bool hfp_armed(void) { return atomic_load_explicit(&g_hfp_armed, memory_order_acquire); }

static bool hfp_bundle_may_arm(NSString *identifier, NSString *bundle_path) {
    return identifier.length > 0 && [bundle_path.pathExtension isEqualToString:@"app"];
}

static dispatch_queue_t hfp_queue(void) {
    static dispatch_queue_t q;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ q = dispatch_queue_create("anomaly.hex.stereo-hfp", DISPATCH_QUEUE_SERIAL); });
    return q;
}

// Writes can block on bluetoothd, so they run in order off the UI thread.
static void hfp_run(dispatch_block_t work) {
    atomic_fetch_add_explicit(&g_hfp_busy, 1u, memory_order_acq_rel);
    dispatch_async(hfp_queue(), ^{
        @autoreleasepool { work(); }
        atomic_fetch_sub_explicit(&g_hfp_busy, 1u, memory_order_acq_rel);
        hex_mac_wake_ui();
    });
}

static AudioObjectPropertyAddress hfp_addr(AudioObjectPropertySelector sel, AudioObjectPropertyScope scope, AudioObjectPropertyElement el) {
    return (AudioObjectPropertyAddress){ sel, scope, el };
}

static bool hfp_read(AudioObjectID obj, AudioObjectPropertyAddress addr, void *out, UInt32 want) {
    if (obj == kAudioObjectUnknown) return false;
    UInt32 sz = want;
    return AudioObjectGetPropertyData(obj, &addr, 0, NULL, &sz, out) == noErr && sz == want;
}

static bool hfp_read_u32(AudioObjectID obj, AudioObjectPropertySelector sel, UInt32 *out) {
    return hfp_read(obj, hfp_addr(sel, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), out, sizeof(*out));
}

static bool hfp_flag(AudioObjectID obj, AudioObjectPropertySelector sel) {
    UInt32 v = 0;
    return hfp_read_u32(obj, sel, &v) && v != 0;
}

static bool hfp_settable(AudioObjectID obj, AudioObjectPropertyAddress addr) {
    Boolean settable = false;
    return AudioObjectIsPropertySettable(obj, &addr, &settable) == noErr && settable;
}

static bool hfp_count_streams(AudioObjectID dev, AudioObjectPropertyScope scope, UInt32 *out) {
    AudioObjectPropertyAddress addr = hfp_addr(kAudioDevicePropertyStreams, scope, kAudioObjectPropertyElementMain);
    UInt32 sz = 0;
    *out = 0;
    if (AudioObjectGetPropertyDataSize(dev, &addr, 0, NULL, &sz) != noErr) return false;
    *out = sz / (UInt32)sizeof(AudioObjectID);
    return true;
}

static UInt32 hfp_streams(AudioObjectID dev, AudioObjectPropertyScope scope) {
    UInt32 n = 0;
    (void)hfp_count_streams(dev, scope, &n);
    return n;
}

static bool hfp_is_bluetooth(AudioObjectID dev) {
    UInt32 kind = 0;
    return hfp_read_u32(dev, kAudioDevicePropertyTransportType, &kind) &&
           (kind == kAudioDeviceTransportTypeBluetooth || kind == kAudioDeviceTransportTypeBluetoothLE);
}

// Fills at most `cap` whole IDs; 0 on failure.
static UInt32 hfp_ids(AudioObjectID obj, AudioObjectPropertySelector sel, AudioObjectPropertyScope scope, AudioObjectID *out, UInt32 cap) {
    AudioObjectPropertyAddress addr = hfp_addr(sel, scope, kAudioObjectPropertyElementMain);
    UInt32 sz = cap * (UInt32)sizeof(AudioObjectID);
    if (AudioObjectGetPropertyData(obj, &addr, 0, NULL, &sz, out) != noErr) return 0;
    return sz / (UInt32)sizeof(AudioObjectID);
}

static AudioObjectID hfp_device_for_uid(NSString *uid) {
    AudioObjectID dev = kAudioObjectUnknown;
    UInt32 sz = sizeof(dev);
    AudioObjectPropertyAddress addr = hfp_addr(kAudioHardwarePropertyTranslateUIDToDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
    CFStringRef ref = (__bridge CFStringRef)uid;
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, sizeof(ref), &ref, &sz, &dev) != noErr) return kAudioObjectUnknown;
    return dev;
}

static NSString *hfp_uid_of(AudioObjectID dev) {
    CFStringRef s = NULL;
    if (!hfp_read(dev, hfp_addr(kAudioDevicePropertyDeviceUID, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &s, sizeof(s))) return nil;
    return CFBridgingRelease(s);
}

// The headset output that carries the switch: a related Bluetooth output, else the ":output" twin
// of an ":input" UID, else the input itself when it also has output streams.
static AudioObjectID hfp_paired_output(AudioObjectID input, NSString *uid) {
    AudioObjectID related[HFP_DEVICE_CAP];
    UInt32 n = hfp_ids(input, kAudioDevicePropertyRelatedDevices, kAudioObjectPropertyScopeGlobal, related, HFP_DEVICE_CAP);
    for (UInt32 i = 0; i < n; i++) {
        AudioObjectID dev = related[i];
        if (dev != input && dev != kAudioObjectUnknown && hfp_is_bluetooth(dev) &&
            hfp_streams(dev, kAudioObjectPropertyScopeOutput) > 0) return dev;
    }
    if ([uid hasSuffix:@":input"]) {
        NSString *stem = [uid substringToIndex:uid.length - @":input".length];
        AudioObjectID twin = hfp_device_for_uid([stem stringByAppendingString:@":output"]);
        if (twin != kAudioObjectUnknown && hfp_streams(twin, kAudioObjectPropertyScopeOutput) > 0) return twin;
    }
    return hfp_streams(input, kAudioObjectPropertyScopeOutput) > 0 ? input : kAudioObjectUnknown;
}

static bool hfp_supported(AudioObjectID output) {
    UInt32 v = 0;
    return output != kAudioObjectUnknown && hfp_read_u32(output, kHfpSupported, &v) && v == 1 &&
           hfp_settable(output, hfp_addr(kHfpFormat, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain));
}

// Unreadable counts as allowed: only an explicit 0 is macOS turning it off.
static bool hfp_allowed(AudioObjectID output) {
    UInt32 v = 0;
    return !(hfp_read_u32(output, kHfpAllowed, &v) && v == 0);
}

static void hfp_changed(void) {
    atomic_fetch_add_explicit(&g_hfp_gen, 1u, memory_order_acq_rel);
    hex_mac_wake_ui();
}

static void hfp_hold(atomic_bool *slot, bool held) {
    if (atomic_exchange_explicit(slot, held, memory_order_acq_rel) != held) hfp_changed();
}

static void hfp_observe_away(void) {
    NSNotificationCenter *ws = NSWorkspace.sharedWorkspace.notificationCenter;
    NSDistributedNotificationCenter *session = NSDistributedNotificationCenter.defaultCenter;
    void (^watch)(NSNotificationCenter *, NSNotificationName, atomic_bool *, bool) =
        ^(NSNotificationCenter *center, NSNotificationName name, atomic_bool *slot, bool held) {
            (void)[center addObserverForName:name object:nil queue:nil usingBlock:^(NSNotification *note) {
                (void)note;
                hfp_hold(slot, held);
            }];
        };
    watch(ws, NSWorkspaceScreensDidSleepNotification, &g_hfp_display_asleep, true);
    watch(ws, NSWorkspaceScreensDidWakeNotification, &g_hfp_display_asleep, false);
    watch(ws, NSWorkspaceWillSleepNotification, &g_hfp_system_asleep, true);
    watch(ws, NSWorkspaceDidWakeNotification, &g_hfp_system_asleep, false);
    watch(session, @"com.apple.screenIsLocked", &g_hfp_locked, true);
    watch(session, @"com.apple.screenIsUnlocked", &g_hfp_locked, false);
    // Observers only report changes, so read the state arming starts in.
    hfp_hold(&g_hfp_display_asleep, CGDisplayIsAsleep(CGMainDisplayID()) != 0);
    NSDictionary *info = CFBridgingRelease(CGSessionCopyCurrentDictionary());
    hfp_hold(&g_hfp_locked, [info[@"CGSSessionScreenIsLocked"] boolValue]);
}

uint64_t hex_mac_hfp_arm(void) {
    @autoreleasepool {
        if (hfp_armed()) return 1u;
        if (!NSThread.isMainThread) return 0u;
        if (!hfp_bundle_may_arm(NSBundle.mainBundle.bundleIdentifier, NSBundle.mainBundle.bundlePath)) return 0u;
        atomic_store_explicit(&g_hfp_armed, true, memory_order_release);
        hfp_observe_away();
        AudioObjectPropertyListenerBlock changed = ^(UInt32 n, const AudioObjectPropertyAddress *addrs) {
            (void)n;
            (void)addrs;
            hfp_changed();
        };
        const AudioObjectPropertySelector watched[] = {
            kAudioHardwarePropertyDevices, kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyServiceRestarted,
        };
        for (size_t i = 0; i < sizeof(watched) / sizeof(watched[0]); i++) {
            AudioObjectPropertyAddress addr = hfp_addr(watched[i], kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
            (void)AudioObjectAddPropertyListenerBlock(kAudioObjectSystemObject, &addr, hfp_queue(), changed);
        }
        return 1u;
    }
}

uint64_t hex_mac_hfp_generation(void) { return atomic_load_explicit(&g_hfp_gen, memory_order_acquire); }

uint64_t hex_mac_hfp_away(void) {
    return atomic_load_explicit(&g_hfp_display_asleep, memory_order_acquire) ||
           atomic_load_explicit(&g_hfp_system_asleep, memory_order_acquire) ||
           atomic_load_explicit(&g_hfp_locked, memory_order_acquire);
}

uint64_t hex_mac_hfp_user_idle_ms(void) {
    if (!hfp_armed()) return 0;
    // Hardware input only, never events apps post. CoreGraphics may report DBL_MAX before any input.
    double s = CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateHIDSystemState, kCGAnyInputEventType);
    return isfinite(s) && s > 0.0 && s < 1.0e9 ? (uint64_t)(s * 1000.0) : 0;
}

// out: input, output (0 = none), Bluetooth, supported, allowed. An empty UID is the default input.
uint64_t hex_mac_hfp_resolve(const uint8_t *uid, uint64_t uid_len, uint64_t *out, uint64_t cap) {
    if (!out || cap < 5u) return 0;
    memset(out, 0, 5u * sizeof(*out));
    if (!hfp_armed()) return 0;
    @autoreleasepool {
        AudioObjectID input = kAudioObjectUnknown;
        if (uid_len == 0) {
            UInt32 v = 0;
            if (hfp_read_u32(kAudioObjectSystemObject, kAudioHardwarePropertyDefaultInputDevice, &v)) input = v;
        } else if (uid) {
            NSString *want = [[NSString alloc] initWithBytes:uid length:(NSUInteger)uid_len encoding:NSUTF8StringEncoding];
            if (want.length) input = hfp_device_for_uid(want);
        }
        if (input == kAudioObjectUnknown) return 0;
        out[0] = input;
        if (!hfp_is_bluetooth(input) || hfp_streams(input, kAudioObjectPropertyScopeInput) == 0) return 1;
        AudioObjectID output = hfp_paired_output(input, hfp_uid_of(input));
        out[1] = output;
        out[2] = 1;
        out[3] = hfp_supported(output) ? 1 : 0;
        out[4] = output != kAudioObjectUnknown && hfp_allowed(output) ? 1 : 0;
        return 1;
    }
}

// out: input alive, output alive, profile, rate, output running, input running, allowed.
uint64_t hex_mac_hfp_probe(uint64_t input, uint64_t output, uint64_t *out, uint64_t cap) {
    if (!out || cap < 7u) return 0;
    memset(out, 0, 7u * sizeof(*out));
    if (!hfp_armed()) return 0;
    AudioObjectID in = (AudioObjectID)input;
    AudioObjectID o = (AudioObjectID)output;
    out[0] = hfp_flag(in, kAudioDevicePropertyDeviceIsAlive);
    out[1] = hfp_flag(o, kAudioDevicePropertyDeviceIsAlive);
    UInt32 profile = 0;
    if (hfp_read_u32(o, kHfpProfile, &profile)) out[2] = profile;
    Float64 rate = 0.0;
    if (hfp_read(o, hfp_addr(kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &rate, sizeof(rate)) &&
        isfinite(rate) && rate > 0.0) out[3] = (uint64_t)(rate + 0.5);
    out[4] = hfp_flag(o, kAudioDevicePropertyDeviceIsRunningSomewhere);
    out[5] = hfp_streams(in, kAudioObjectPropertyScopeInput) > 0 && hfp_flag(in, kAudioDevicePropertyDeviceIsRunningSomewhere);
    out[6] = hfp_allowed(o) ? 1 : 0;
    return 1;
}

// out: this process records from `input`, another one does. Returns 0 when any read fails, so a
// dropped process is never mistaken for one that stopped.
uint64_t hex_mac_hfp_recorders(uint64_t input, uint64_t *out, uint64_t cap) {
    if (!out || cap < 2u) return 0;
    out[0] = out[1] = 0;
    if (!hfp_armed()) return 0;
    size_t n = 0;
    AudioObjectID *procs = hex_copy_process_list(&n);
    if (!procs) return 0;
    uint64_t ok = 1;
    for (size_t i = 0; i < n && ok; i++) {
        UInt32 recording = 0;
        if (!hfp_read_u32(procs[i], kAudioProcessPropertyIsRunningInput, &recording)) { ok = 0; break; }
        if (!recording) continue;
        AudioObjectID devs[HFP_DEVICE_CAP];
        AudioObjectPropertyAddress addr = hfp_addr(kAudioProcessPropertyDevices, kAudioObjectPropertyScopeInput, kAudioObjectPropertyElementMain);
        UInt32 sz = sizeof(devs);
        if (AudioObjectGetPropertyData(procs[i], &addr, 0, NULL, &sz, devs) != noErr) { ok = 0; break; }
        bool uses = false;
        for (UInt32 d = 0; d < sz / (UInt32)sizeof(devs[0]); d++) uses |= devs[d] == (AudioObjectID)input;
        if (!uses) continue;
        pid_t pid = 0;
        if (!hfp_read(procs[i], hfp_addr(kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), &pid, sizeof(pid))) { ok = 0; break; }
        out[pid == getpid() ? 0 : 1] = 1;
    }
    free(procs);
    return ok;
}

uint64_t hex_mac_hfp_own_output_running(void) {
    return hfp_armed() && hfp_flag(hex_self_audio_process_object(), kAudioProcessPropertyIsRunningOutput);
}

uint64_t hex_mac_hfp_any_blocked(void) {
    if (!hfp_armed()) return 0;
    AudioObjectID devs[HFP_DEVICE_CAP];
    UInt32 n = hfp_ids(kAudioObjectSystemObject, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, devs, HFP_DEVICE_CAP);
    for (UInt32 i = 0; i < n; i++) {
        UInt32 supported = 0;
        if (hfp_is_bluetooth(devs[i]) && hfp_streams(devs[i], kAudioObjectPropertyScopeOutput) > 0 &&
            hfp_read_u32(devs[i], kHfpSupported, &supported) && supported == 1 && !hfp_allowed(devs[i])) return 1;
    }
    return 0;
}

// ---- Queued writes ----

uint64_t hex_mac_hfp_busy(void) { return atomic_load_explicit(&g_hfp_busy, memory_order_acquire) != 0u; }

// Kept per output, so one headset's refused write never reads as another's.
static void hfp_note_format(AudioObjectID output, bool ok) {
    pthread_mutex_lock(&g_hfp_format_mu);
    size_t slot = HFP_KEEPER_CAP;
    for (size_t i = 0; i < HFP_KEEPER_CAP; i++) {
        if (g_hfp_refused[i] == output) { slot = i; break; }
        if (g_hfp_refused[i] == kAudioObjectUnknown && slot == HFP_KEEPER_CAP) slot = i;
    }
    if (slot < HFP_KEEPER_CAP) g_hfp_refused[slot] = ok ? kAudioObjectUnknown : output;
    pthread_mutex_unlock(&g_hfp_format_mu);
}

uint64_t hex_mac_hfp_format_ok(uint64_t output) {
    bool ok = true;
    pthread_mutex_lock(&g_hfp_format_mu);
    for (size_t i = 0; i < HFP_KEEPER_CAP; i++) ok &= output == kAudioObjectUnknown || g_hfp_refused[i] != (AudioObjectID)output;
    pthread_mutex_unlock(&g_hfp_format_mu);
    return ok;
}

uint64_t hex_mac_hfp_set_format(uint64_t output, uint64_t stereo) {
    if (!hfp_armed()) return 0;
    hfp_run(^{
        AudioObjectPropertyAddress addr = hfp_addr(kHfpFormat, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
        NSDictionary *format = @{ @"kBluetoothAudioDevicePropertyFormat": @(stereo ? (int)1 : (int)0) };
        CFDictionaryRef ref = (__bridge CFDictionaryRef)format;
        OSStatus st = AudioObjectSetPropertyData((AudioObjectID)output, &addr, 0, NULL, sizeof(ref), &ref);
        hfp_note_format((AudioObjectID)output, st == noErr);
    });
    return 1;
}

// Never reached with data: every stream is off.
static OSStatus hfp_silent_io(AudioObjectID dev, const AudioTimeStamp *now, const AudioBufferList *in, const AudioTimeStamp *in_t,
                              AudioBufferList *out, const AudioTimeStamp *out_t, void *client) {
    (void)dev; (void)now; (void)in; (void)in_t; (void)out; (void)out_t; (void)client;
    return noErr;
}

// One on/off word per stream, all off. Returns the record's size, or 0 when it does not fit.
static size_t hfp_stream_usage_off(void *buf, size_t cap, AudioDeviceIOProcID proc, UInt32 streams) {
    size_t need = offsetof(AudioHardwareIOProcStreamUsage, mStreamIsOn) + (size_t)streams * sizeof(UInt32);
    if (need > cap) return 0;
    memset(buf, 0, need);
    AudioHardwareIOProcStreamUsage *usage = buf;
    usage->mIOProc = (void *)proc;
    usage->mNumberStreams = streams;
    return need;
}

static bool hfp_streams_off(AudioObjectID dev, AudioDeviceIOProcID proc, AudioObjectPropertyScope scope) {
    UInt32 streams = 0;
    bool known = hfp_count_streams(dev, scope, &streams);
    // An input whose streams can't be read may still have one on, which would open the microphone.
    if (!known || (streams == 0 && scope == kAudioObjectPropertyScopeInput)) return false;
    if (streams == 0) return true;
    _Alignas(AudioHardwareIOProcStreamUsage) uint8_t buf[512];
    size_t sz = hfp_stream_usage_off(buf, sizeof(buf), proc, streams);
    AudioObjectPropertyAddress addr = hfp_addr(kAudioDevicePropertyIOProcStreamUsage, scope, kAudioObjectPropertyElementMain);
    return sz > 0 && AudioObjectSetPropertyData(dev, &addr, 0, NULL, (UInt32)sz, buf) == noErr;
}

static HfpKeeper *hfp_keeper_slot(AudioObjectID dev) {
    for (size_t i = 0; i < HFP_KEEPER_CAP; i++) {
        if (g_hfp_keepers[i].device == dev) return &g_hfp_keepers[i];
    }
    return NULL;
}

// Holds the input running with every stream off, so the link stays up while Hex receives no audio
// and macOS shows no microphone in use.
uint64_t hex_mac_hfp_keeper_start(uint64_t input) {
    if (!hfp_armed() || input == kAudioObjectUnknown) return 0;
    hfp_run(^{
        AudioObjectID dev = (AudioObjectID)input;
        pthread_mutex_lock(&g_hfp_keeper_mu);
        bool held = hfp_keeper_slot(dev) != NULL;
        pthread_mutex_unlock(&g_hfp_keeper_mu);
        if (held) return;
        AudioDeviceIOProcID proc = NULL;
        if (AudioDeviceCreateIOProcID(dev, hfp_silent_io, NULL, &proc) != noErr || !proc) return;
        bool started = hfp_streams_off(dev, proc, kAudioObjectPropertyScopeInput) &&
                       hfp_streams_off(dev, proc, kAudioObjectPropertyScopeOutput) &&
                       AudioDeviceStart(dev, proc) == noErr;
        if (started) {
            pthread_mutex_lock(&g_hfp_keeper_mu);
            HfpKeeper *slot = hfp_keeper_slot(kAudioObjectUnknown);
            if (slot) *slot = (HfpKeeper){ dev, proc };
            pthread_mutex_unlock(&g_hfp_keeper_mu);
            if (slot) return;
            AudioDeviceStop(dev, proc);
        }
        AudioDeviceDestroyIOProcID(dev, proc);
    });
    return 1;
}

uint64_t hex_mac_hfp_keeper_stop(uint64_t input) {
    if (!hfp_armed() || input == kAudioObjectUnknown) return 0;
    hfp_run(^{
        pthread_mutex_lock(&g_hfp_keeper_mu);
        HfpKeeper *slot = hfp_keeper_slot((AudioObjectID)input);
        HfpKeeper held = slot ? *slot : (HfpKeeper){ 0 };
        if (slot) *slot = (HfpKeeper){ 0 };
        pthread_mutex_unlock(&g_hfp_keeper_mu);
        if (!held.proc) return;
        AudioDeviceStop(held.device, held.proc);
        AudioDeviceDestroyIOProcID(held.device, held.proc);
    });
    return 1;
}

uint64_t hex_mac_hfp_keeper_running(uint64_t input) {
    if (input == kAudioObjectUnknown) return 0;
    pthread_mutex_lock(&g_hfp_keeper_mu);
    bool held = hfp_keeper_slot((AudioObjectID)input) != NULL;
    pthread_mutex_unlock(&g_hfp_keeper_mu);
    return held;
}

// ---- Volume ----

static AudioObjectPropertyAddress hfp_volume_addr(UInt32 element) {
    return element == HFP_VIRTUAL_MAIN_ELEMENT
        ? hfp_addr(kVirtualMain, kAudioObjectPropertyScopeOutput, kAudioObjectPropertyElementMain)
        : hfp_addr(kAudioDevicePropertyVolumeScalar, kAudioObjectPropertyScopeOutput, element);
}

static bool hfp_volume_get(AudioObjectID dev, UInt32 element, Float32 *level) {
    return hfp_read(dev, hfp_volume_addr(element), level, sizeof(*level)) && isfinite(*level);
}

// Left and right when both can be set, else one balanced or main volume. Returns the count.
uint64_t hex_mac_hfp_volume_read(uint64_t output, uint64_t *elements, uint64_t e_cap, float *levels, uint64_t l_cap) {
    if (!hfp_armed() || !elements || !levels || e_cap < 2u || l_cap < 2u) return 0;
    AudioObjectID dev = (AudioObjectID)output;
    uint64_t n = 0;
    bool read_only = false;
    for (UInt32 el = 1; el <= 2; el++) {
        Float32 v = 0;
        if (!hfp_volume_get(dev, el, &v)) continue;
        if (!hfp_settable(dev, hfp_volume_addr(el))) { read_only = true; continue; }
        elements[n] = el;
        levels[n++] = v;
    }
    if (n > 0 && !read_only) return n;
    const UInt32 fallback[2] = {
        read_only ? HFP_VIRTUAL_MAIN_ELEMENT : kAudioObjectPropertyElementMain,
        read_only ? kAudioObjectPropertyElementMain : HFP_VIRTUAL_MAIN_ELEMENT,
    };
    for (size_t i = 0; i < 2; i++) {
        Float32 v = 0;
        if (hfp_volume_get(dev, fallback[i], &v) && hfp_settable(dev, hfp_volume_addr(fallback[i]))) {
            elements[0] = fallback[i];
            levels[0] = v;
            return 1;
        }
    }
    return 0;
}

uint64_t hex_mac_hfp_volume_write(uint64_t output, uint64_t element, float level) {
    if (!hfp_armed() || !isfinite(level)) return 0;
    hfp_run(^{
        AudioObjectPropertyAddress addr = hfp_volume_addr((UInt32)element);
        Float32 v = fminf(fmaxf(level, 0.0f), 1.0f);
        (void)AudioObjectSetPropertyData((AudioObjectID)output, &addr, 0, NULL, sizeof(v), &v);
    });
    return 1;
}
