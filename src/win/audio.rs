//! Core Audio: list outputs, read defaults per role, set defaults, listen for changes.

use super::policy::{IPolicyConfig, POLICY_CONFIG_CLIENT};
use jackflip::logic::{Defaults, Device, FormFactor, Role};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY, WPARAM};
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    PKEY_AudioEndpoint_FormFactor, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToStringAlloc, PropVariantToUInt32,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, PCWSTR, PWSTR, Result};

/// Window that receives `WM_AUDIO_CHANGED`.
static TARGET: AtomicIsize = AtomicIsize::new(0);
/// Coalesces bursts: one posted refresh covers every event until the UI thread handles it.
static PENDING: AtomicBool = AtomicBool::new(false);

pub fn take_pending() {
    PENDING.store(false, Ordering::Release);
}

fn erole(r: Role) -> ERole {
    match r {
        Role::Console => eConsole,
        Role::Multimedia => eMultimedia,
        Role::Communications => eCommunications,
    }
}

pub struct Audio {
    en: IMMDeviceEnumerator,
    policy: IPolicyConfig,
    client: Option<IMMNotificationClient>,
}

impl Audio {
    pub fn new() -> Result<Self> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
            Ok(Self {
                en,
                policy,
                client: None,
            })
        }
    }

    /// Starts posting `msg` to `hwnd` whenever an output, its state, or a default changes.
    pub fn listen(&mut self, hwnd: HWND, msg: u32) -> Result<()> {
        TARGET.store(hwnd.0 as isize, Ordering::Release);
        MSG.store(msg as isize, Ordering::Release);
        let client: IMMNotificationClient = Notifier.into();
        unsafe { self.en.RegisterEndpointNotificationCallback(&client)? };
        self.client = Some(client);
        Ok(())
    }

    pub fn active_outputs(&self) -> Result<Vec<Device>> {
        unsafe {
            let col = self.en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let n = col.GetCount()?;
            let mut out = Vec::with_capacity(n as usize);
            for i in 0..n {
                let Ok(dev) = col.Item(i) else { continue };
                let Some(id) = device_id(&dev) else { continue };
                let (name, form) = match dev.OpenPropertyStore(STGM_READ) {
                    Ok(store) => (
                        read_string(&store, &PKEY_Device_FriendlyName)
                            .unwrap_or_else(|| id.clone()),
                        read_u32(&store, &PKEY_AudioEndpoint_FormFactor)
                            .map_or(FormFactor::Other, FormFactor::from_raw),
                    ),
                    Err(_) => (id.clone(), FormFactor::Other),
                };
                out.push(Device { id, name, form });
            }
            Ok(out)
        }
    }

    pub fn defaults(&self) -> Defaults {
        let get = |r: Role| unsafe {
            self.en
                .GetDefaultAudioEndpoint(eRender, erole(r))
                .ok()
                .and_then(|d| device_id(&d))
        };
        Defaults {
            console: get(Role::Console),
            multimedia: get(Role::Multimedia),
            communications: get(Role::Communications),
        }
    }

    pub fn set_default(&self, id: &str, roles: &[Role]) -> Result<()> {
        let wide = HSTRING::from(id);
        for &r in roles {
            unsafe {
                self.policy
                    .SetDefaultEndpoint(PCWSTR(wide.as_ptr()), erole(r))
                    .ok()?
            };
        }
        Ok(())
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        if let Some(client) = self.client.take() {
            unsafe {
                let _ = self.en.UnregisterEndpointNotificationCallback(&client);
            }
        }
    }
}

unsafe fn device_id(dev: &IMMDevice) -> Option<String> {
    unsafe {
        let p: PWSTR = dev.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

unsafe fn read_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let mut pv = store.GetValue(key).ok()?;
        let s = PropVariantToStringAlloc(&pv).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        let _ = PropVariantClear(&mut pv);
        s.filter(|s| !s.is_empty())
    }
}

unsafe fn read_u32(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<u32> {
    unsafe {
        let mut pv = store.GetValue(key).ok()?;
        let v = PropVariantToUInt32(&pv).ok();
        let _ = PropVariantClear(&mut pv);
        v
    }
}

static MSG: AtomicIsize = AtomicIsize::new(0);

fn notify() {
    if PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    let raw = TARGET.load(Ordering::Acquire);
    if raw == 0 {
        PENDING.store(false, Ordering::Release);
        return;
    }
    let msg = MSG.load(Ordering::Acquire) as u32;
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    if unsafe { PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0)) }.is_err() {
        PENDING.store(false, Ordering::Release);
    }
}

/// Runs on Core Audio's worker threads. Must never block (per the IMMNotificationClient
/// contract), so it only posts a message to the UI thread.
struct Notifier;

windows::core::implement_decl! {
    impl Notifier as Notifier_Impl: [IMMNotificationClient]
}

impl IMMNotificationClient_Impl for Notifier_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> Result<()> {
        notify();
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> Result<()> {
        notify();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> Result<()> {
        notify();
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, _role: ERole, _id: &PCWSTR) -> Result<()> {
        if flow == eRender {
            notify();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _id: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        // Only a rename matters; other properties change often and are irrelevant here.
        if key.fmtid == PKEY_Device_FriendlyName.fmtid && key.pid == PKEY_Device_FriendlyName.pid {
            notify();
        }
        Ok(())
    }
}
