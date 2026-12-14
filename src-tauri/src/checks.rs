//! PC and cable checks: tells the user why no iPhone shows up.

use serde::Serialize;

use crate::device::{get_usbmuxd, list_devices};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Running,
    Stopped,
    Missing,
}

/// An Apple (VID 05AC) USB device that Windows currently sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppleUsb {
    pub instance_id: String,
    /// USB product id. Apple keyboards and mice share VID 05AC; only
    /// 0x1290..=0x12FF are iOS devices.
    pub pid: u16,
    /// PnP problem code is not zero (driver missing or failed).
    pub has_problem: bool,
}

impl AppleUsb {
    fn is_phone(&self) -> bool {
        (0x1290..=0x12FF).contains(&self.pid)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Diagnosis {
    Ready,
    DriverMissing,
    DriverStopped,
    DriverBroken,
    /// A phone is on USB but usbmuxd doesn't list it yet (just plugged in).
    Connecting,
    NoPhoneSeen,
    PhoneNeedsTrust,
}

pub fn diagnose(
    service: ServiceState,
    usbmuxd_ok: bool,
    apple_usb: &[AppleUsb],
    muxd_devices: usize,
    unpaired: bool,
    phone_seen_polls: u32,
) -> Diagnosis {
    match service {
        ServiceState::Missing => return Diagnosis::DriverMissing,
        ServiceState::Stopped => return Diagnosis::DriverStopped,
        ServiceState::Running => {}
    }
    if !usbmuxd_ok {
        return Diagnosis::DriverBroken;
    }
    if muxd_devices == 0 {
        let phone_with_problem = apple_usb.iter().any(|d| d.is_phone() && d.has_problem);
        let phone_present = apple_usb.iter().any(|d| d.is_phone());
        return if phone_with_problem || (phone_present && phone_seen_polls >= 2) {
            Diagnosis::DriverBroken
        } else if phone_present {
            Diagnosis::Connecting
        } else {
            Diagnosis::NoPhoneSeen
        };
    }
    if unpaired {
        return Diagnosis::PhoneNeedsTrust;
    }
    Diagnosis::Ready
}

#[cfg(windows)]
mod probes {
    use super::{AppleUsb, ServiceState};
    use windows::{
        Win32::{
            Devices::DeviceAndDriverInstallation::{
                CM_DEVNODE_STATUS_FLAGS, CM_GETIDLIST_FILTER_ENUMERATOR,
                CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CM_Get_DevNode_Status,
                CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_Locate_DevNodeW,
                CM_PROB, CR_SUCCESS,
            },
            System::Services::{
                CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
                SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START_PENDING,
                SERVICE_STATUS,
            },
        },
        core::{HRESULT, PCWSTR, w},
    };

    /// None when the answer can't be known (e.g. access denied).
    pub fn service_state() -> Option<ServiceState> {
        unsafe {
            let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
            let state = match OpenServiceW(scm, w!("Apple Mobile Device Service"), SERVICE_QUERY_STATUS)
            {
                Err(e) if e.code() == HRESULT::from_win32(1060) => Some(ServiceState::Missing),
                Err(_) => None,
                Ok(svc) => {
                    let mut status = SERVICE_STATUS::default();
                    let state = if QueryServiceStatus(svc, &mut status).is_err() {
                        None
                    } else if status.dwCurrentState == SERVICE_RUNNING
                        || status.dwCurrentState == SERVICE_START_PENDING
                    {
                        Some(ServiceState::Running)
                    } else {
                        Some(ServiceState::Stopped)
                    };
                    let _ = CloseServiceHandle(svc);
                    state
                }
            };
            let _ = CloseServiceHandle(scm);
            state
        }
    }

    /// Parses the product id out of `USB\VID_05AC&PID_12A8\...`.
    pub fn parse_apple_pid(instance_id: &str) -> Option<u16> {
        let upper = instance_id.to_ascii_uppercase();
        let rest = upper.strip_prefix("USB\\VID_05AC&PID_")?;
        u16::from_str_radix(rest.get(..4)?, 16).ok()
    }

    pub fn apple_usb_devices() -> Vec<AppleUsb> {
        let mut out = Vec::new();
        unsafe {
            let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
            let mut len = 0u32;
            if CM_Get_Device_ID_List_SizeW(&mut len, w!("USB"), flags) != CR_SUCCESS || len == 0 {
                return out;
            }
            let mut buf = vec![0u16; len as usize];
            if CM_Get_Device_ID_ListW(w!("USB"), &mut buf, flags) != CR_SUCCESS {
                return out;
            }
            for id in buf.split(|&c| c == 0).filter(|s| !s.is_empty()) {
                let instance_id = String::from_utf16_lossy(id);
                let Some(pid) = parse_apple_pid(&instance_id) else {
                    continue;
                };
                let mut wide: Vec<u16> = id.to_vec();
                wide.push(0);
                let mut devinst = 0u32;
                let mut has_problem = false;
                if CM_Locate_DevNodeW(&mut devinst, PCWSTR(wide.as_ptr()), CM_LOCATE_DEVNODE_NORMAL)
                    == CR_SUCCESS
                {
                    let mut status = CM_DEVNODE_STATUS_FLAGS(0);
                    let mut problem = CM_PROB(0);
                    if CM_Get_DevNode_Status(&mut status, &mut problem, devinst, 0) == CR_SUCCESS {
                        has_problem = problem.0 != 0;
                    }
                }
                out.push(AppleUsb {
                    instance_id,
                    pid,
                    has_problem,
                });
            }
        }
        out
    }
}

#[cfg(not(windows))]
mod probes {
    use super::{AppleUsb, ServiceState};

    pub fn service_state() -> Option<ServiceState> {
        Some(ServiceState::Running)
    }

    pub fn parse_apple_pid(_instance_id: &str) -> Option<u16> {
        None
    }

    pub fn apple_usb_devices() -> Vec<AppleUsb> {
        Vec::new()
    }
}

/// Runs all probes and returns what is wrong, or `Ready`.
///
/// "Unpaired" means usbmuxd lists the device but lockdown fails for it
/// (the `Err` entries of `list_devices`), which is what an untrusted PC looks like.
#[tauri::command]
pub async fn pc_check(phone_seen_polls: u32) -> Diagnosis {
    let known = probes::service_state();
    let apple_usb = probes::apple_usb_devices();

    // Unknown service state (e.g. access denied): let usbmuxd decide.
    let probe_muxd = !matches!(known, Some(ServiceState::Missing | ServiceState::Stopped));
    let (usbmuxd_ok, muxd_devices, unpaired) = if probe_muxd {
        match get_usbmuxd().await {
            Err(_) => (false, 0, false),
            Ok(conn) => {
                drop(conn);
                match list_devices().await {
                    Err(_) => (false, 0, false),
                    Ok(list) => (true, list.len(), list.iter().any(|d| d.is_err())),
                }
            }
        }
    } else {
        (false, 0, false)
    };

    let service = known.unwrap_or(if usbmuxd_ok {
        ServiceState::Running
    } else {
        ServiceState::Stopped
    });

    diagnose(service, usbmuxd_ok, &apple_usb, muxd_devices, unpaired, phone_seen_polls)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(has_problem: bool) -> AppleUsb {
        AppleUsb {
            instance_id: r"USB\VID_05AC&PID_12A8\abc".into(),
            pid: 0x12A8,
            has_problem,
        }
    }

    #[test]
    fn missing_service() {
        assert_eq!(
            diagnose(ServiceState::Missing, false, &[], 0, false, 0),
            Diagnosis::DriverMissing
        );
    }

    #[test]
    fn stopped_service() {
        assert_eq!(
            diagnose(ServiceState::Stopped, false, &[phone(false)], 0, false, 0),
            Diagnosis::DriverStopped
        );
    }

    #[test]
    fn apple_usb_with_problem_and_no_muxd_device() {
        assert_eq!(
            diagnose(ServiceState::Running, true, &[phone(true)], 0, false, 0),
            Diagnosis::DriverBroken
        );
    }

    #[test]
    fn no_apple_usb() {
        assert_eq!(
            diagnose(ServiceState::Running, true, &[], 0, false, 0),
            Diagnosis::NoPhoneSeen
        );
    }

    #[test]
    fn apple_keyboard_is_not_a_phone() {
        let keyboard = AppleUsb {
            instance_id: r"USB\VID_05AC&PID_0256\xyz".into(),
            pid: 0x0256,
            has_problem: true,
        };
        assert_eq!(
            diagnose(ServiceState::Running, true, &[keyboard], 0, false, 0),
            Diagnosis::NoPhoneSeen
        );
    }

    #[test]
    fn muxd_device_unpaired() {
        assert_eq!(
            diagnose(ServiceState::Running, true, &[phone(false)], 1, true, 0),
            Diagnosis::PhoneNeedsTrust
        );
    }

    #[test]
    fn all_good() {
        assert_eq!(
            diagnose(ServiceState::Running, true, &[phone(false)], 1, false, 0),
            Diagnosis::Ready
        );
    }

    #[cfg(windows)]
    #[test]
    fn parses_apple_pid() {
        assert_eq!(probes::parse_apple_pid(r"USB\VID_05AC&PID_12A8\abc"), Some(0x12A8));
        assert_eq!(probes::parse_apple_pid(r"USB\VID_046D&PID_C52B\abc"), None);
    }

    #[test]
    fn phone_on_usb_but_muxd_empty_is_driver_broken() {
        assert_eq!(
            diagnose(ServiceState::Running, true, &[phone(false)], 0, false, 2),
            Diagnosis::DriverBroken
        );
    }

    #[test]
    fn phone_just_plugged_in_gives_no_cable_advice() {
        assert_eq!(
            diagnose(ServiceState::Running, true, &[phone(false)], 0, false, 0),
            Diagnosis::Connecting
        );
    }
}
