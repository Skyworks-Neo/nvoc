//! Process elevation probe shared by the boot-time installers.
//!
//! `nvoc-autostart install`/`uninstall` touch root-owned systemd units or the
//! machine's Task Scheduler store; the write itself fails with a platform
//! error, but a pre-flight check gives a clearer message.
//!
//! Windows uses the UAC-expanded token flag (`TOKEN_ELEVATION`), Linux the
//! effective uid. Every other target reports `false`: there is no elevation
//! concept the installers can rely on.

/// Whether the current process can perform machine-wide configuration.
///
/// On Windows this is `TokenElevation.TokenIsElevated` (an Administrator
/// process with UAC consent), not merely membership in the Administrators
/// group. On Linux it is `geteuid() == 0`.
pub fn is_elevated() -> bool {
    imp::is_elevated()
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TokenElevation};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    pub fn is_elevated() -> bool {
        const TOKEN_QUERY: u32 = 0x0008;
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut returned: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elevation as *mut _ as *mut core::ffi::c_void,
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            );
            CloseHandle(token);
            ok != 0 && elevation.TokenIsElevated != 0
        }
    }
}

#[cfg(unix)]
mod imp {
    pub fn is_elevated() -> bool {
        // SAFETY: geteuid has no preconditions and cannot fail.
        unsafe { libc::geteuid() == 0 }
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    pub fn is_elevated() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    /// The probe must not panic on any platform; the boolean value is
    /// environment-dependent and deliberately not asserted.
    #[test]
    fn probe_is_total() {
        let _ = super::is_elevated();
    }
}
