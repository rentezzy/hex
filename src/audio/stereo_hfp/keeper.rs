//! Airband's InputKeeper: holds a Bluetooth headset's input device running
//! with a silent IOProc whose every stream is switched off
//! (`kAudioDevicePropertyIOProcStreamUsage`), so the link stays in call audio
//! (Stereo HFP once switched) and a dictation's stream starts at once, while
//! Hex receives no audio and keeps no capture stream open.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_audio::{
    AudioDeviceCreateIOProcID, AudioDeviceDestroyIOProcID, AudioDeviceIOProcID, AudioDeviceStart,
    AudioDeviceStop, AudioObjectGetPropertyDataSize, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectSetPropertyData, kAudioDevicePropertyIOProcStreamUsage, kAudioDevicePropertyStreams,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeInput,
    kAudioObjectPropertyScopeOutput,
};
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp};

/// Never reached with data: every stream is off.
unsafe extern "C-unwind" fn silent(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    _input: NonNull<AudioBufferList>,
    _input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    _client: *mut c_void,
) -> i32 {
    0
}

/// A running silent IOProc on one input device; dropping it stops it.
pub(super) struct Keeper {
    device: AudioObjectID,
    proc_id: AudioDeviceIOProcID,
    started: bool,
}

// SAFETY: the IOProc ID is an opaque CoreAudio handle used only through
// thread-safe HAL calls.
unsafe impl Send for Keeper {}

impl Keeper {
    /// Starts holding `device`, as Airband's `startHolding`.
    pub(super) fn start(device: AudioObjectID) -> Option<Self> {
        let mut proc_id: AudioDeviceIOProcID = None;
        // SAFETY: `silent` matches `AudioDeviceIOProc` and `proc_id`
        // outlives the call.
        let status = unsafe {
            AudioDeviceCreateIOProcID(
                device,
                Some(silent),
                std::ptr::null_mut(),
                NonNull::from(&mut proc_id),
            )
        };
        if status != 0 || proc_id.is_none() {
            tracing::warn!(status, "could not create the headset keeper's IOProc");
            return None;
        }
        let mut keeper = Self {
            device,
            proc_id,
            started: false,
        };
        if !(keeper.disable_streams(kAudioObjectPropertyScopeInput)
            && keeper.disable_streams(kAudioObjectPropertyScopeOutput))
        {
            return None;
        }
        // SAFETY: `proc_id` was just created on `device`.
        let status = unsafe { AudioDeviceStart(device, keeper.proc_id) };
        if status != 0 {
            tracing::warn!(status, "could not start the headset keeper");
            return None;
        }
        keeper.started = true;
        tracing::info!("holding the headset's microphone warm with no stream open");
        Some(keeper)
    }

    /// Switches every stream of `scope` off for this IOProc, so it holds
    /// the device running without pulling audio. A scope without streams
    /// needs nothing.
    fn disable_streams(&self, scope: u32) -> bool {
        let mut address = AudioObjectPropertyAddress {
            mSelector: kAudioDevicePropertyStreams,
            mScope: scope,
            mElement: kAudioObjectPropertyElementMain,
        };
        let mut size = 0_u32;
        // SAFETY: `address` and `size` outlive the call.
        let status = unsafe {
            AudioObjectGetPropertyDataSize(
                self.device,
                NonNull::from(&mut address),
                0,
                std::ptr::null(),
                NonNull::from(&mut size),
            )
        };
        if status != 0 {
            return true;
        }
        let streams = size as usize / std::mem::size_of::<AudioObjectID>();
        if streams == 0 {
            return true;
        }
        // AudioHardwareIOProcStreamUsage: the IOProc, the stream count, and
        // one on/off word per stream, all off.
        let header = std::mem::size_of::<*mut c_void>() + std::mem::size_of::<u32>();
        let total = header + streams * std::mem::size_of::<u32>();
        let words = total.div_ceil(std::mem::size_of::<u64>());
        let mut usage = vec![0_u64; words];
        let bytes = usage.as_mut_ptr().cast::<u8>();
        let proc_ptr: *mut c_void = self
            .proc_id
            .map_or(std::ptr::null_mut(), |proc| proc as *mut c_void);
        // SAFETY: `usage` holds at least `total` zeroed bytes, aligned for a
        // pointer; the header fields are written at their C offsets.
        unsafe {
            bytes.cast::<*mut c_void>().write(proc_ptr);
            bytes
                .add(std::mem::size_of::<*mut c_void>())
                .cast::<u32>()
                .write_unaligned(streams as u32);
        }
        let mut address = AudioObjectPropertyAddress {
            mSelector: kAudioDevicePropertyIOProcStreamUsage,
            mScope: scope,
            mElement: kAudioObjectPropertyElementMain,
        };
        // SAFETY: the data is `total` bytes of a valid stream usage record.
        let status = unsafe {
            AudioObjectSetPropertyData(
                self.device,
                NonNull::from(&mut address),
                0,
                std::ptr::null(),
                total as u32,
                NonNull::new_unchecked(bytes.cast()),
            )
        };
        if status != 0 {
            tracing::warn!(status, scope, "could not switch the keeper's streams off");
            return false;
        }
        true
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        // SAFETY: `proc_id` was created on `device`; it is stopped only if
        // it started, and destroyed exactly once.
        unsafe {
            if self.started {
                AudioDeviceStop(self.device, self.proc_id);
            }
            AudioDeviceDestroyIOProcID(self.device, self.proc_id);
        }
        if self.started {
            tracing::info!("let go of the headset's warm microphone");
        }
    }
}
