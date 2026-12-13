//! `IPolicyConfig`: the undocumented COM interface Windows' own Sound panel uses to set the
//! default endpoint. There is no public API for this.
//!
//! Vtable order cross-checked against two independent declarations: the `com-policy-config`
//! crate (`IPolicyConfig_Vtbl`) and EreTIk's `PolicyConfig.h` (as used by Sunshine).
//! Only `SetDefaultEndpoint` is called; the slots before it exist to keep its offset right.
#![allow(non_snake_case, clippy::too_many_arguments)]

use core::ffi::c_void;
use windows::Win32::Media::Audio::ERole;
use windows::core::{GUID, HRESULT, IUnknown, PCWSTR};

/// `CLSID_CPolicyConfigClient`
pub const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

windows::core::interface_decl! {
    unsafe trait IPolicyConfig(IPolicyConfig_Vtbl, IPolicyConfig_Impl): IUnknown
        = 0xf8679f50_850a_41cf_9c72_430f290290c8
    {
        unsafe fn GetMixFormat(&self, device: PCWSTR, format: *mut *mut c_void) -> HRESULT;
        unsafe fn GetDeviceFormat(&self, device: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
        unsafe fn ResetDeviceFormat(&self, device: PCWSTR) -> HRESULT;
        unsafe fn SetDeviceFormat(&self, device: PCWSTR, endpoint: *mut c_void, mix: *mut c_void) -> HRESULT;
        unsafe fn GetProcessingPeriod(&self, device: PCWSTR, default: i32, period: *mut i64, min: *mut i64) -> HRESULT;
        unsafe fn SetProcessingPeriod(&self, device: PCWSTR, period: *mut i64) -> HRESULT;
        unsafe fn GetShareMode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
        unsafe fn SetShareMode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
        unsafe fn GetPropertyValue(&self, device: PCWSTR, fx: i32, key: *const c_void, value: *mut c_void) -> HRESULT;
        unsafe fn SetPropertyValue(&self, device: PCWSTR, fx: i32, key: *const c_void, value: *mut c_void) -> HRESULT;
        unsafe fn SetDefaultEndpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
        unsafe fn SetEndpointVisibility(&self, device: PCWSTR, visible: i32) -> HRESULT;
    }
}
