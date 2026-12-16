//! System audio mixer (Windows WASAPI) and live hardware stats (CPU, RAM,
//! battery) for the expanded Kryoto overlay.
//!
//! Uses documented Win32 COM interfaces (`IMMDeviceEnumerator`,
//! `IAudioEndpointVolume`, `IAudioSessionManager2`, `ISimpleAudioVolume`) and
//! `sysinfo` + `GetSystemPowerStatus`.

use serde::Serialize;
use std::sync::Mutex;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSession {
    pub pid: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioState {
    pub supported: bool,
    pub device_name: String,
    pub volume: f32,
    pub muted: bool,
    pub sessions: Vec<AudioSession>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemStats {
    pub cpu_percent: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
}

static SYS: Mutex<Option<System>> = Mutex::new(None);

#[tauri::command]
pub fn overlay_system_stats() -> SystemStats {
    let mut guard = SYS.lock().unwrap_or_else(|e| e.into_inner());
    let sys = guard.get_or_insert_with(|| {
        System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::everything())
                .with_memory(MemoryRefreshKind::everything()),
        )
    });
    sys.refresh_cpu_usage();
    sys.refresh_memory();

    let cpu_percent = sys.global_cpu_usage();
    let ram_used_bytes = sys.used_memory();
    let ram_total_bytes = sys.total_memory();
    let (battery_percent, battery_charging) = read_battery();

    SystemStats {
        cpu_percent,
        ram_used_bytes,
        ram_total_bytes,
        battery_percent,
        battery_charging,
    }
}

#[cfg(windows)]
fn read_battery() -> (Option<u8>, bool) {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: plain Win32 query into a zeroed local struct.
    unsafe {
        let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut status) == 0 {
            return (None, false);
        }
        // 128 = no system battery; 255 = unknown.
        if status.BatteryFlag == 128 || status.BatteryLifePercent > 100 {
            return (None, false);
        }
        let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
        (Some(status.BatteryLifePercent), charging)
    }
}

#[cfg(not(windows))]
fn read_battery() -> (Option<u8>, bool) {
    (None, false)
}

#[tauri::command]
pub fn overlay_audio_state() -> AudioState {
    #[cfg(windows)]
    {
        win_audio::get_state().unwrap_or_else(|_| AudioState {
            supported: false,
            device_name: String::new(),
            volume: 1.0,
            muted: false,
            sessions: Vec::new(),
        })
    }
    #[cfg(not(windows))]
    {
        AudioState {
            supported: false,
            device_name: String::new(),
            volume: 1.0,
            muted: false,
            sessions: Vec::new(),
        }
    }
}

#[tauri::command]
pub fn overlay_audio_set_volume(volume: f32) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_audio::set_master_volume(volume.clamp(0.0, 1.0))
    }
    #[cfg(not(windows))]
    {
        let _ = volume;
        Err("System audio control is currently Windows only.".into())
    }
}

#[tauri::command]
pub fn overlay_audio_set_mute(muted: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_audio::set_master_mute(muted)
    }
    #[cfg(not(windows))]
    {
        let _ = muted;
        Err("System audio control is currently Windows only.".into())
    }
}

#[tauri::command]
pub fn overlay_audio_session_volume(pid: u32, volume: f32) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_audio::set_session_volume(pid, volume.clamp(0.0, 1.0))
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, volume);
        Err("System audio control is currently Windows only.".into())
    }
}

#[tauri::command]
pub fn overlay_audio_session_mute(pid: u32, muted: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_audio::set_session_mute(pid, muted)
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, muted);
        Err("System audio control is currently Windows only.".into())
    }
}

#[cfg(windows)]
mod win_audio {
    use super::{AudioSession, AudioState};
    use std::collections::HashMap;
    use windows::core::Interface;
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::S_OK;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, AudioSessionStateActive, AudioSessionStateExpired,
        IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
        STGM_READ,
    };

    struct ComGuard(bool);
    impl ComGuard {
        fn enter() -> Self {
            // SAFETY: initializing COM on the current thread; if already initialized in another
            // apartment mode (`RPC_E_CHANGED_MODE`), we do not call `CoUninitialize`.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            Self(hr.is_ok())
        }
    }
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn default_device() -> Result<IMMDevice, String> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("Audio enumerator unavailable: {e}"))?;
            enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| format!("No default audio output device: {e}"))
        }
    }

    fn device_friendly_name(device: &IMMDevice) -> String {
        unsafe {
            let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
                return "Default Output".into();
            };
            let Ok(prop) = store.GetValue(&PKEY_Device_FriendlyName) else {
                return "Default Output".into();
            };
            let s = prop.to_string();
            if s.trim().is_empty() {
                "Default Output".into()
            } else {
                s
            }
        }
    }

    fn exe_name_for_pid(pid: u32) -> Option<String> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(handle);
            if !ok || len == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let file = std::path::Path::new(&path)
                .file_stem()
                .and_then(|s| s.to_str())?
                .trim();
            if file.is_empty() {
                None
            } else {
                Some(file.to_string())
            }
        }
    }

    pub fn get_state() -> Result<AudioState, String> {
        let _com = ComGuard::enter();
        let device = default_device()?;
        let device_name = device_friendly_name(&device);
        let (volume, muted) = unsafe {
            let ep: IAudioEndpointVolume = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("Endpoint volume unavailable: {e}"))?;
            let vol = ep.GetMasterVolumeLevelScalar().unwrap_or(1.0);
            let mute = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            (vol, mute)
        };

        let mut by_pid: HashMap<u32, AudioSession> = HashMap::new();
        unsafe {
            if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                if let Ok(list) = mgr.GetSessionEnumerator() {
                    let count = list.GetCount().unwrap_or(0);
                    for i in 0..count {
                        let Ok(ctrl) = list.GetSession(i) else { continue };
                        let state = ctrl.GetState().unwrap_or(AudioSessionStateExpired);
                        if state == AudioSessionStateExpired {
                            continue;
                        }
                        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                            continue;
                        };
                        let is_sys = ctrl2.IsSystemSoundsSession() == S_OK;
                        let pid = if is_sys {
                            0
                        } else {
                            ctrl2.GetProcessId().unwrap_or(0)
                        };
                        if !is_sys && pid == 0 {
                            continue;
                        }
                        let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else {
                            continue;
                        };
                        let s_vol = simple.GetMasterVolume().unwrap_or(1.0);
                        let s_mute = simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        let active = state == AudioSessionStateActive;

                        let name = if is_sys {
                            "System Sounds".to_string()
                        } else {
                            let raw = ctrl
                                .GetDisplayName()
                                .ok()
                                .and_then(|pw| {
                                    let s = pw.to_string().ok();
                                    windows::Win32::System::Com::CoTaskMemFree(Some(
                                        pw.0 as *const _,
                                    ));
                                    s
                                })
                                .unwrap_or_default();
                            if !raw.trim().is_empty() && !raw.starts_with('@') {
                                raw.trim().to_string()
                            } else {
                                exe_name_for_pid(pid).unwrap_or_else(|| format!("App ({pid})"))
                            }
                        };

                        by_pid
                            .entry(pid)
                            .and_modify(|existing| {
                                existing.active |= active;
                            })
                            .or_insert(AudioSession {
                                pid,
                                name,
                                volume: s_vol,
                                muted: s_mute,
                                active,
                            });
                    }
                }
            }
        }

        let mut sessions: Vec<AudioSession> = by_pid.into_values().collect();
        sessions.sort_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then_with(|| (a.pid == 0).cmp(&(b.pid == 0)))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        Ok(AudioState {
            supported: true,
            device_name,
            volume,
            muted,
            sessions,
        })
    }

    pub fn set_master_volume(volume: f32) -> Result<(), String> {
        let _com = ComGuard::enter();
        let device = default_device()?;
        unsafe {
            let ep: IAudioEndpointVolume = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("Endpoint volume unavailable: {e}"))?;
            ep.SetMasterVolumeLevelScalar(volume, std::ptr::null())
                .map_err(|e| format!("Could not set volume: {e}"))
        }
    }

    pub fn set_master_mute(muted: bool) -> Result<(), String> {
        let _com = ComGuard::enter();
        let device = default_device()?;
        unsafe {
            let ep: IAudioEndpointVolume = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("Endpoint volume unavailable: {e}"))?;
            ep.SetMute(muted, std::ptr::null())
                .map_err(|e| format!("Could not change mute: {e}"))
        }
    }

    fn update_sessions(
        pid: u32,
        mut apply: impl FnMut(&ISimpleAudioVolume) -> windows::core::Result<()>,
    ) -> Result<(), String> {
        let _com = ComGuard::enter();
        let device = default_device()?;
        unsafe {
            let mgr: IAudioSessionManager2 = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("Audio session manager unavailable: {e}"))?;
            let list = mgr
                .GetSessionEnumerator()
                .map_err(|e| format!("Audio sessions unavailable: {e}"))?;
            let count = list.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(ctrl) = list.GetSession(i) else { continue };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let is_sys = ctrl2.IsSystemSoundsSession() == S_OK;
                let s_pid = if is_sys {
                    0
                } else {
                    ctrl2.GetProcessId().unwrap_or(0)
                };
                if s_pid == pid {
                    if let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() {
                        apply(&simple).map_err(|e| format!("Could not update app audio: {e}"))?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn set_session_volume(pid: u32, volume: f32) -> Result<(), String> {
        update_sessions(pid, |s| unsafe {
            s.SetMasterVolume(volume, std::ptr::null())
        })
    }

    pub fn set_session_mute(pid: u32, muted: bool) -> Result<(), String> {
        update_sessions(pid, |s| unsafe {
            s.SetMute(muted, std::ptr::null())
        })
    }
}
