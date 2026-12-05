//! CoreAudio reads and writes for Labs › High-quality AirPods audio:
//! BTAudioHALPlugin's private Stereo HFP selectors, the headset's paired
//! output, and its per-channel output volume.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectIsPropertySettable, AudioObjectPropertyAddress, AudioObjectPropertySelector,
    AudioObjectSetPropertyData, kAudioDevicePropertyDeviceIsAlive,
    kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioDevicePropertyNominalSampleRate,
    kAudioDevicePropertyRelatedDevices, kAudioDevicePropertyStreams,
    kAudioDevicePropertyTransportType, kAudioDevicePropertyVolumeScalar,
    kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE,
    kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDevices,
    kAudioHardwarePropertyTranslateUIDToDevice, kAudioObjectPropertyElementMain,
    kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeInput,
    kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString};

/// `'shsp'`: the headset supports Stereo HFP (UInt32 0 or 1).
const STEREO_HFP_SUPPORTED: AudioObjectPropertySelector = u32::from_be_bytes(*b"shsp");
/// `'btfo'`: the requested format, a CFDictionary keyed by [`FORMAT_KEY`].
const FORMAT: AudioObjectPropertySelector = u32::from_be_bytes(*b"btfo");
/// `'avcp'`: the active Bluetooth audio profile, a FourCC.
const PROFILE: AudioObjectPropertySelector = u32::from_be_bytes(*b"avcp");
const FORMAT_KEY: &str = "kBluetoothAudioDevicePropertyFormat";

/// `'tacl'`: A2DP, output-only stereo music audio.
pub(super) const A2DP: u32 = u32::from_be_bytes(*b"tacl");
/// `'tsco'`: SCO call audio, which Stereo HFP upgrades to 48 kHz stereo.
pub(super) const SCO: u32 = u32::from_be_bytes(*b"tsco");

/// The `btfo` values: back to A2DP, or Stereo HFP (High Stereo).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Format {
    A2dp = 0,
    StereoHfp = 1,
}

fn address(
    selector: AudioObjectPropertySelector,
    scope: u32,
    element: u32,
) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: element,
    }
}

fn read<T: Copy + Default>(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    qualifier: Option<(NonNull<c_void>, u32)>,
) -> Option<T> {
    if object == 0 {
        return None;
    }
    let mut address = address;
    let mut value = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    let (qualifier, qualifier_size) = qualifier.map_or((std::ptr::null(), 0), |(data, size)| {
        (data.as_ptr().cast_const(), size)
    });
    // SAFETY: `address`, `size`, and `value` outlive the call, and `size` is
    // `value`'s size, so CoreAudio writes at most that many bytes.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut address),
            qualifier_size,
            qualifier,
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0 && size as usize == std::mem::size_of::<T>()).then_some(value)
}

fn read_u32(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Option<u32> {
    read(
        object,
        address(
            selector,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain,
        ),
        None,
    )
}

/// The device a CoreAudio UID names, if it is present.
pub(super) fn device_for_uid(uid: &str) -> Option<AudioObjectID> {
    let uid = CFString::from_str(uid);
    let uid_ref: *const CFString = &*uid;
    read::<u32>(
        kAudioObjectSystemObject as AudioObjectID,
        address(
            kAudioHardwarePropertyTranslateUIDToDevice,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain,
        ),
        Some((
            NonNull::from(&uid_ref).cast(),
            std::mem::size_of::<*const CFString>() as u32,
        )),
    )
    .filter(|device| *device != 0)
}

pub(super) fn default_input() -> Option<AudioObjectID> {
    read_u32(
        kAudioObjectSystemObject as AudioObjectID,
        kAudioHardwarePropertyDefaultInputDevice,
    )
    .filter(|device| *device != 0)
}

pub(super) fn is_alive(device: AudioObjectID) -> bool {
    read_u32(device, kAudioDevicePropertyDeviceIsAlive).is_some_and(|alive| alive != 0)
}

/// Whether any process is running IO on the device.
pub(super) fn is_running(device: AudioObjectID) -> bool {
    read_u32(device, kAudioDevicePropertyDeviceIsRunningSomewhere)
        .is_some_and(|running| running != 0)
}

pub(super) fn profile(device: AudioObjectID) -> Option<u32> {
    read_u32(device, PROFILE)
}

pub(super) fn sample_rate(device: AudioObjectID) -> Option<f64> {
    read(
        device,
        address(
            kAudioDevicePropertyNominalSampleRate,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain,
        ),
        None,
    )
}

/// Whether a device is a Bluetooth headset's input.
#[cfg_attr(test, allow(dead_code))]
pub(super) fn is_bluetooth_input(device: AudioObjectID) -> bool {
    is_bluetooth(device) && has_input(device)
}

fn is_bluetooth(device: AudioObjectID) -> bool {
    read_u32(device, kAudioDevicePropertyTransportType).is_some_and(|kind| {
        kind == kAudioDeviceTransportTypeBluetooth || kind == kAudioDeviceTransportTypeBluetoothLE
    })
}

fn stream_count(device: AudioObjectID, scope: u32) -> usize {
    let mut address = address(
        kAudioDevicePropertyStreams,
        scope,
        kAudioObjectPropertyElementMain,
    );
    let mut size = 0_u32;
    // SAFETY: `address` and `size` outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            device,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    };
    if status == 0 {
        size as usize / std::mem::size_of::<u32>()
    } else {
        0
    }
}

fn related_devices(device: AudioObjectID) -> Vec<AudioObjectID> {
    let mut address = address(
        kAudioDevicePropertyRelatedDevices,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain,
    );
    let mut size = 0_u32;
    // SAFETY: `address` and `size` outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            device,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    };
    let count = size as usize / std::mem::size_of::<AudioObjectID>();
    if status != 0 || count == 0 {
        return Vec::new();
    }
    let mut devices = vec![0 as AudioObjectID; count];
    // Rounded down to whole IDs, so CoreAudio never writes past `devices`.
    let mut size = (count * std::mem::size_of::<AudioObjectID>()) as u32;
    // SAFETY: `devices` holds `size` bytes, and `address` and `size` outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::new_unchecked(devices.as_mut_ptr()).cast(),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    devices.truncate(size as usize / std::mem::size_of::<AudioObjectID>());
    devices
}

/// The Bluetooth output device that carries a headset input's Stereo HFP
/// switch: a related Bluetooth device with output streams, else the
/// `:output` twin of an `:input` UID, else the input itself when it also
/// has output streams.
pub(super) fn paired_output(input: AudioObjectID, input_uid: &str) -> Option<AudioObjectID> {
    if !is_bluetooth(input) {
        return None;
    }
    let has_output =
        |device: AudioObjectID| stream_count(device, kAudioObjectPropertyScopeOutput) > 0;
    related_devices(input)
        .into_iter()
        .find(|&device| {
            device != input && device != 0 && is_bluetooth(device) && has_output(device)
        })
        .or_else(|| {
            input_uid
                .strip_suffix(":input")
                .and_then(|stem| device_for_uid(&format!("{stem}:output")))
                .filter(|&device| has_output(device))
        })
        .or_else(|| has_output(input).then_some(input))
}

/// Whether the headset supports Stereo HFP and lets the format be set:
/// AirPods Pro 2 and later, and AirPods 4, on macOS 26. macOS may still
/// have it turned off for now ([`stereo_hfp_allowed`]).
pub(super) fn stereo_hfp_supported(output: AudioObjectID) -> bool {
    if read_u32(output, STEREO_HFP_SUPPORTED) != Some(1) {
        return false;
    }
    let mut address = address(
        FORMAT,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain,
    );
    let mut settable: u8 = 0;
    // SAFETY: `address` and `settable` outlive the call.
    let status = unsafe {
        AudioObjectIsPropertySettable(
            output,
            NonNull::from(&mut address),
            NonNull::from(&mut settable),
        )
    };
    status == 0 && settable != 0
}

/// Whether macOS allows Stereo HFP for the headset right now: bluetoothd
/// clears `'shal'` while a Bluetooth LE device it can't share the radio with
/// is connected. `'shen'` says nothing here, as Airband found: it only reads
/// whether the current HFP codec is stereo, so it is 0 in A2DP.
pub(super) fn stereo_hfp_allowed(output: AudioObjectID) -> bool {
    read_u32(output, STEREO_HFP_ALLOWED) != Some(0)
}

/// `'shal'`: Stereo HFP is allowed for the headset right now (UInt32 0 or
/// 1). bluetoothd clears it while a Bluetooth LE device it can't share the
/// radio with is connected.
const STEREO_HFP_ALLOWED: AudioObjectPropertySelector = u32::from_be_bytes(*b"shal");

/// Whether a connected headset supports Stereo HFP but macOS has turned it
/// off (`'shal'` reads 0), Airband's `isBlockedByHID`.
pub(super) fn stereo_hfp_blocked() -> bool {
    all_devices().into_iter().any(|device| {
        is_bluetooth(device)
            && stream_count(device, kAudioObjectPropertyScopeOutput) > 0
            && read_u32(device, STEREO_HFP_SUPPORTED) == Some(1)
            && read_u32(device, STEREO_HFP_ALLOWED) == Some(0)
    })
}

fn all_devices() -> Vec<AudioObjectID> {
    let system = kAudioObjectSystemObject as AudioObjectID;
    let mut address = address(
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain,
    );
    let mut size = 0_u32;
    // SAFETY: `address` and `size` outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            system,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    };
    let count = size as usize / std::mem::size_of::<AudioObjectID>();
    if status != 0 || count == 0 {
        return Vec::new();
    }
    let mut devices = vec![0 as AudioObjectID; count];
    let mut size = (count * std::mem::size_of::<AudioObjectID>()) as u32;
    // SAFETY: `devices` holds exactly `size` bytes, and `address` and `size`
    // outlive the call.
    let status = unsafe {
        AudioObjectGetPropertyData(
            system,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(devices.as_mut_slice()).cast(),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    devices.truncate(size as usize / std::mem::size_of::<AudioObjectID>());
    devices
}

/// Whether an input device has input streams; a headset's input twin does.
pub(super) fn has_input(device: AudioObjectID) -> bool {
    stream_count(device, kAudioObjectPropertyScopeInput) > 0
}

/// Asks BTAudioHALPlugin for a format; returns CoreAudio's status.
pub(super) fn set_format(output: AudioObjectID, format: Format) -> i32 {
    let key = CFString::from_str(FORMAT_KEY);
    let value = CFNumber::new_i32(format as i32);
    let dictionary: CFRetained<CFDictionary<CFString, CFNumber>> =
        CFDictionary::from_slices(&[&*key], &[&*value]);
    let dictionary_ref: *const CFDictionary<CFString, CFNumber> = &*dictionary;
    let mut address = address(
        FORMAT,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain,
    );
    // SAFETY: the data is one CFDictionaryRef that `dictionary` keeps alive
    // through the call; the plugin retains what it keeps.
    unsafe {
        AudioObjectSetPropertyData(
            output,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            std::mem::size_of::<*const CFDictionary<CFString, CFNumber>>() as u32,
            NonNull::from(&dictionary_ref).cast(),
        )
    }
}

/// The pseudo-element [`volume_elements`] returns for the virtual main
/// volume (`'vmvc'`), which macOS keeps balanced across channels.
const VIRTUAL_MAIN: u32 = u32::MAX;
const VIRTUAL_MAIN_VOLUME: AudioObjectPropertySelector = u32::from_be_bytes(*b"vmvc");

fn volume_address(element: u32) -> AudioObjectPropertyAddress {
    if element == VIRTUAL_MAIN {
        address(
            VIRTUAL_MAIN_VOLUME,
            kAudioObjectPropertyScopeOutput,
            kAudioObjectPropertyElementMain,
        )
    } else {
        address(
            kAudioDevicePropertyVolumeScalar,
            kAudioObjectPropertyScopeOutput,
            element,
        )
    }
}

fn volume_settable(output: AudioObjectID, element: u32) -> bool {
    let mut address = volume_address(element);
    let mut settable: u8 = 0;
    // SAFETY: `address` and `settable` outlive the call.
    let status = unsafe {
        AudioObjectIsPropertySettable(
            output,
            NonNull::from(&mut address),
            NonNull::from(&mut settable),
        )
    };
    status == 0 && settable != 0
}

/// The output volumes to keep: the channels that can be read and set, else
/// the virtual main volume when a channel is read-only (falling back to the
/// main element), else the main element and then the virtual main volume.
pub(super) fn volume_elements(output: AudioObjectID) -> Vec<u32> {
    let usable =
        |element: u32| channel_volume(output, element).map(|_| volume_settable(output, element));
    let channels: Vec<(u32, Option<bool>)> = [1, 2]
        .into_iter()
        .map(|element| (element, usable(element)))
        .collect();
    let fallbacks: &[u32] = if channels.iter().any(|(_, usable)| *usable == Some(false)) {
        &[VIRTUAL_MAIN, kAudioObjectPropertyElementMain]
    } else {
        let settable: Vec<u32> = channels
            .iter()
            .filter(|(_, usable)| *usable == Some(true))
            .map(|(element, _)| *element)
            .collect();
        if !settable.is_empty() {
            return settable;
        }
        &[kAudioObjectPropertyElementMain, VIRTUAL_MAIN]
    };
    fallbacks
        .iter()
        .copied()
        .find(|&element| usable(element) == Some(true))
        .into_iter()
        .collect()
}

pub(super) fn channel_volume(output: AudioObjectID, element: u32) -> Option<f32> {
    read::<f32>(output, volume_address(element), None).filter(|volume| volume.is_finite())
}

pub(super) fn set_channel_volume(output: AudioObjectID, element: u32, volume: f32) {
    let mut address = volume_address(element);
    let mut value = volume.clamp(0.0, 1.0);
    // SAFETY: `address` and `value` outlive the call, and the size is `value`'s.
    let status = unsafe {
        AudioObjectSetPropertyData(
            output,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            std::mem::size_of::<f32>() as u32,
            NonNull::from(&mut value).cast(),
        )
    };
    if status != 0 {
        tracing::debug!(status, element, "could not set a headset channel's volume");
    }
}

/// The CoreAudio UID of a device.
pub(super) fn uid_of(device: AudioObjectID) -> Option<String> {
    use objc2_core_audio::{
        AudioObjectGetPropertyData, AudioObjectPropertyAddress, kAudioDevicePropertyDeviceUID,
        kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    };
    use objc2_core_foundation::{CFRetained, CFString};
    use std::ptr::NonNull;

    let mut address = AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyDeviceUID,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut uid: *const CFString = std::ptr::null();
    let mut size = std::mem::size_of::<*const CFString>() as u32;
    // SAFETY: CoreAudio writes one retained CFStringRef into `uid`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut uid).cast(),
        )
    };
    let uid = NonNull::new(uid.cast_mut()).filter(|_| status == 0)?;
    // SAFETY: the property hands over a +1 reference.
    let uid = unsafe { CFRetained::from_raw(uid) };
    Some(uid.to_string())
}
