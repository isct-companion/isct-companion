//! The Windows campus VPN helper: a LocalSystem service on a named pipe,
//! installed once through the UAC prompt. The helper binary is its own
//! installer (`isct-vpn-helper.exe install`, crates/vpn-helper/src/windows.rs).
use super::helper::{io_error, Install};
use app_core::vpn::VpnError;
use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
use std::{io::ErrorKind, path::Path, time::Duration};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use vpn_protocol::{PIPE_PATH, SERVICE_NAME};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, ERROR_PIPE_BUSY, HANDLE};
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_MANAGER_CONNECT,
    SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS_PROCESS,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// The helper binary in the app's `resources/vpn`.
pub(crate) const HELPER: &str = "isct-vpn-helper.exe";

/// A connection to the helper's pipe.
pub(crate) async fn connect() -> Result<NamedPipeClient, VpnError> {
    for _ in 0..20 {
        match ClientOptions::new().open(PIPE_PATH) {
            Ok(pipe) => return served_by_helper(pipe),
            // Every instance is serving another client for a moment.
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            // No pipe: either the installer never ran or the service is not
            // running, which the service manager tells apart.
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(match service() {
                    Service::Missing => VpnError::HelperNotInstalled,
                    _ => VpnError::HelperUnreachable("the helper is not running".into()),
                });
            }
            Err(error) => return Err(io_error(error)),
        }
    }
    Err(VpnError::Timeout)
}

/// The pipe, if the running helper service is its server. While the service
/// is down any local process can create a pipe under its name, and the
/// session cookie goes over this one.
fn served_by_helper(pipe: NamedPipeClient) -> Result<NamedPipeClient, VpnError> {
    let mut server = 0u32;
    unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut server) }
        .map_err(|error| VpnError::HelperUnreachable(error.to_string()))?;
    match service() {
        Service::Running(process) if process == server => Ok(pipe),
        _ => Err(VpnError::HelperUnreachable(
            "the helper's pipe is served by another process".into(),
        )),
    }
}

/// What the service manager knows of the helper service.
enum Service {
    Missing,
    Stopped,
    Running(u32),
}

fn service() -> Service {
    unsafe {
        let Ok(manager) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else {
            return Service::Missing;
        };
        let name = HSTRING::from(SERVICE_NAME);
        let found = match OpenServiceW(manager, &name, SERVICE_QUERY_STATUS) {
            Ok(service) => {
                let mut status = SERVICE_STATUS_PROCESS::default();
                let bytes = std::slice::from_raw_parts_mut(
                    (&mut status as *mut SERVICE_STATUS_PROCESS).cast::<u8>(),
                    std::mem::size_of::<SERVICE_STATUS_PROCESS>(),
                );
                let mut needed = 0u32;
                let queried =
                    QueryServiceStatusEx(service, SC_STATUS_PROCESS_INFO, Some(bytes), &mut needed);
                let _ = CloseServiceHandle(service);
                match queried {
                    Ok(()) if status.dwCurrentState == SERVICE_RUNNING => {
                        Service::Running(status.dwProcessId)
                    }
                    _ => Service::Stopped,
                }
            }
            Err(_) => Service::Missing,
        };
        let _ = CloseServiceHandle(manager);
        found
    }
}

/// Runs the bundled helper's installer through the UAC prompt and waits for
/// it.
pub(crate) fn run_install(resources: &Path) -> Result<Install, String> {
    let file: Vec<u16> = resources
        .join(HELPER)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let parameters = HSTRING::from(format!(
        "install --server {}",
        app_core::vpn::f5::CAMPUS_APM_HOST
    ));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(Install::Declined);
        }
        return Err(format!(
            "the campus VPN helper could not be installed: {error}"
        ));
    }
    let process = info.hProcess;
    if process.is_invalid() {
        return Err("the campus VPN helper installer did not start".into());
    }
    let mut code = 1u32;
    unsafe {
        WaitForSingleObject(process, INFINITE);
        let _ = GetExitCodeProcess(process, &mut code);
        let _ = CloseHandle(process);
    }
    if code == 0 {
        Ok(Install::Ready)
    } else {
        Err("the campus VPN helper could not be installed".into())
    }
}
