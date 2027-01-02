//! System audio mixer (Windows WASAPI) and live hardware stats (CPU, RAM,
//! battery) for the expanded Kryoto overlay.
//!
//! Uses documented Win32 COM interfaces (`IMMDeviceEnumerator`,
//! `IAudioEndpointVolume`, `IAudioSessionManager2`, `ISimpleAudioVolume`) and
//! `sysinfo` + `GetSystemPowerStatus`. Every command is `(async)`: these calls
//! can take a while and must not run on the window's own thread.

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

#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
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

#[tauri::command(async)]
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

    /// The program's file, with its folder.
    fn exe_path(pid: u32) -> Option<String> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        if pid == 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: the handle is closed here, and `buf` and `len` outlive the call that fills them.
        let ok = unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(handle);
            ok
        };
        (ok && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }

    fn file_stem(path: &str) -> Option<String> {
        let stem = std::path::Path::new(path).file_stem()?.to_str()?.trim();
        (!stem.is_empty()).then(|| stem.to_string())
    }

    /// The name a program gives itself ("Hades", not "Hades_x64_vk"), which
    /// Windows' own volume mixer shows too. None when it says nothing.
    pub(super) fn described(path: &str) -> Option<String> {
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
        };
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let file = wide(path);
        // SAFETY: `data` is as large as Windows asked for and outlives every pointer read from
        // it; each value is read only for the length Windows reports.
        unsafe {
            let size = GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut());
            if size == 0 {
                return None;
            }
            let mut data = vec![0u8; size as usize];
            if GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
                return None;
            }
            let value = |key: &str| {
                let mut at = std::ptr::null_mut();
                let mut len = 0u32;
                let found = VerQueryValueW(data.as_ptr().cast(), wide(key).as_ptr(), &mut at, &mut len) != 0;
                (found && !at.is_null() && len > 0).then_some((at, len as usize))
            };
            let (at, len) = value("\\VarFileInfo\\Translation")?;
            if len < 4 {
                return None;
            }
            let lang = std::ptr::read_unaligned(at.cast::<[u16; 2]>());
            let (at, len) = value(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang[0], lang[1]))?;
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(at.cast::<u16>(), len));
            let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
            (!text.is_empty() && text.chars().count() <= 60).then(|| text.to_string())
        }
    }

    const WEBVIEW: &str = "msedgewebview2";

    /// The program a web view belongs to: its sound comes from a helper of its own.
    fn webview_host(pid: u32) -> Option<String> {
        use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
        static SYS: std::sync::Mutex<Option<(std::time::Instant, System)>> = std::sync::Mutex::new(None);
        let mut slot = SYS.lock().unwrap_or_else(|e| e.into_inner());
        let stale = slot.as_ref().is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(5));
        if stale {
            let mut sys = System::new();
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
            *slot = Some((std::time::Instant::now(), sys));
        }
        let sys = &slot.as_ref().unwrap().1;
        let mut at = Pid::from_u32(pid);
        for _ in 0..6 {
            at = sys.process(at)?.parent()?;
            let path = exe_path(at.as_u32())?;
            if !file_stem(&path)?.eq_ignore_ascii_case(WEBVIEW) {
                return Some(path);
            }
        }
        None
    }

    /// Names found so far: the panel asks every few seconds, and a program's
    /// name does not change. Kept per program and file, as Windows gives a
    /// closed program's number out again.
    static NAMES: std::sync::Mutex<Option<HashMap<(u32, String), String>>> = std::sync::Mutex::new(None);

    fn program_name(pid: u32) -> Option<String> {
        let path = exe_path(pid)?;
        let key = (pid, path);
        let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        let names = names.get_or_insert_with(HashMap::new);
        if let Some(name) = names.get(&key) {
            return Some(name.clone());
        }
        let stem = file_stem(&key.1)?;
        let host = if stem.eq_ignore_ascii_case(WEBVIEW) { webview_host(pid) } else { None };
        let name = match host {
            Some(host) => described(&host).or_else(|| file_stem(&host)).unwrap_or(stem),
            None => described(&key.1).unwrap_or(stem),
        };
        if names.len() > 200 {
            names.clear();
        }
        names.insert(key, name.clone());
        Some(name)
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
                            "System sounds".to_string()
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
                                program_name(pid).unwrap_or_else(|| format!("App ({pid})"))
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

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn a_program_is_named_as_it_names_itself() {
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        assert!(super::win_audio::described(&format!("{windows}\\System32\\cmd.exe")).is_some());
        assert_eq!(super::win_audio::described(&format!("{windows}\\win.ini")), None);
        assert_eq!(super::win_audio::described("Z:\\nothing\\here.exe"), None);
    }
}
