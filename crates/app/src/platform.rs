//! What differs between macOS and Windows, in one place, so that the rest of
//! the app reads the same on both.

use std::path::{Path, PathBuf};

/// The user's home folder: `HOME` on macOS, the profile folder on Windows.
pub fn home() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.filter(|home| !home.is_empty()).map(PathBuf::from)
}

/// Where deleted files go, as the system calls it.
pub const TRASH: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
pub const MOVE_TO_TRASH: &str = if cfg!(windows) { "Move to Recycle Bin" } else { "Move to Trash" };

/// A command for `program` that opens no console window on Windows, where
/// every console program would otherwise flash one up.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    build::no_window(&mut command);
    command
}

/// The program as Windows ships it, such as `C:\\Windows\\System32\\tar.exe`.
/// Git for Windows can put its own tar and curl first on the `PATH`, and its
/// tar reads `C:` in a path as the name of another computer. Elsewhere the name.
pub fn system_program(name: &str) -> std::ffi::OsString {
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        let program = std::path::Path::new(&root).join("System32").join(format!("{name}.exe"));
        if program.is_file() {
            return program.into_os_string();
        }
    }
    name.into()
}

/// Megabytes free on the disk that holds `path`.
pub fn free_megabytes(path: &Path) -> Option<u64> {
    imp::free_bytes(path).map(|bytes| bytes / 1_000_000)
}

/// The system and its version, such as `macOS 15.1 (aarch64)` or
/// `Windows 10.0.22631 (x86_64)`. Read once, as it starts a program.
pub fn system() -> String {
    static SYSTEM: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SYSTEM
        .get_or_init(|| {
            let arch = std::env::consts::ARCH;
            match imp::version() {
                Some(version) => format!("{} {version} ({arch})", imp::NAME),
                None => format!("{} ({arch})", imp::NAME),
            }
        })
        .clone()
}

/// Turns `\\?\C:\x` into `C:\x`. `canonicalize` gives the long form on Windows,
/// which TeX, Typst and Pandoc refuse and which never equals a path as typed.
pub fn plain_path(path: PathBuf) -> PathBuf {
    build::plain_path(path)
}

/// The hour and minute of the wall clock, for the presenter view.
pub fn clock() -> (u32, u32) {
    imp::clock()
}

/// What the system says about a screen, found by its gpui display id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    /// The computer's own panel rather than one plugged in. None where the
    /// system does not say.
    pub builtin: Option<bool>,
    /// The name the device gives itself, such as `DELL U2720Q`.
    pub name: Option<String>,
    /// How it is plugged in, such as `HDMI`, where the system says (Windows).
    pub connection: Option<&'static str>,
}

/// All screens by gpui display id, read in one go. Cheap; only called while a
/// menu with the choice is open or a talk starts.
pub fn screens() -> Vec<(u64, Screen)> {
    imp::screens()
}

/// Keeps the screens on and the computer awake while it lives, so that a
/// talk never goes dark or shows a screen saver between two slides.
pub struct KeepAwake(#[allow(dead_code)] imp::Awake);

impl KeepAwake {
    pub fn new() -> Self {
        Self(imp::Awake::new())
    }
}

#[cfg(not(windows))]
mod imp {
    use std::{os::unix::ffi::OsStrExt, path::Path, process::Command};

    pub const NAME: &str = if cfg!(target_os = "macos") { "macOS" } else { "Linux" };

    /// `caffeinate` holds the assertion and lets go when it is killed, or when
    /// the editor ends in any way (`-w`), so a crash never keeps the Mac awake.
    pub struct Awake(Option<std::process::Child>);

    impl Awake {
        pub fn new() -> Self {
            let child = cfg!(target_os = "macos")
                .then(|| Command::new("/usr/bin/caffeinate").args(["-d", "-i", "-w", &std::process::id().to_string()]).spawn().ok())
                .flatten();
            Self(child)
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take() {
                child.kill().ok();
                child.wait().ok();
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn screens() -> Vec<(u64, super::Screen)> {
        Vec::new()
    }

    /// NSScreen through the Objective-C runtime, as the app has no Cocoa
    /// crate: `localizedName` and the CGDirectDisplayID that gpui uses as id.
    #[cfg(target_os = "macos")]
    pub fn screens() -> Vec<(u64, super::Screen)> {
        use std::ffi::{CStr, c_char, c_void};
        type Id = *mut c_void;
        #[link(name = "AppKit", kind = "framework")]
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn objc_getClass(name: *const c_char) -> Id;
            fn sel_registerName(name: *const c_char) -> Id;
            fn objc_msgSend();
            fn CGDisplayIsBuiltin(display: u32) -> u32;
        }
        // SAFETY: each call casts objc_msgSend to the exact signature of the
        // method sent, on objects that answer it; nil answers 0 or nil.
        unsafe {
            let send: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let send_index: unsafe extern "C" fn(Id, Id, usize) -> Id = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let send_object: unsafe extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let send_text: unsafe extern "C" fn(Id, Id, *const c_char) -> Id = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let send_count: unsafe extern "C" fn(Id, Id) -> usize = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let send_u32: unsafe extern "C" fn(Id, Id) -> u32 = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let send_chars: unsafe extern "C" fn(Id, Id) -> *const c_char = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let sel = |name: &CStr| sel_registerName(name.as_ptr());
            let screen_class = objc_getClass(c"NSScreen".as_ptr());
            let string_class = objc_getClass(c"NSString".as_ptr());
            if screen_class.is_null() || string_class.is_null() {
                return Vec::new();
            }
            let all = send(screen_class, sel(c"screens"));
            let key = send_text(string_class, sel(c"stringWithUTF8String:"), c"NSScreenNumber".as_ptr());
            (0..send_count(all, sel(c"count")))
                .filter_map(|index| {
                    let screen = send_index(all, sel(c"objectAtIndex:"), index);
                    let number = send_object(send(screen, sel(c"deviceDescription")), sel(c"objectForKey:"), key);
                    if number.is_null() {
                        return None;
                    }
                    let id = send_u32(number, sel(c"unsignedIntValue"));
                    let name = send(screen, sel(c"localizedName"));
                    let chars = if name.is_null() { std::ptr::null() } else { send_chars(name, sel(c"UTF8String")) };
                    let name = (!chars.is_null()).then(|| CStr::from_ptr(chars).to_string_lossy().trim().to_string()).filter(|name| !name.is_empty());
                    Some((id as u64, super::Screen { builtin: Some(CGDisplayIsBuiltin(id) != 0), name, connection: None }))
                })
                .collect()
        }
    }

    pub fn clock() -> (u32, u32) {
        // SAFETY: time(NULL) only reads the clock, localtime_r fills the struct it is given.
        let mut local: libc::tm = unsafe { std::mem::zeroed() };
        let now = unsafe { libc::time(std::ptr::null_mut()) };
        if unsafe { libc::localtime_r(&now, &mut local) }.is_null() {
            return (0, 0);
        }
        (local.tm_hour as u32, local.tm_min as u32)
    }

    pub fn free_bytes(path: &Path) -> Option<u64> {
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: statvfs fills the struct it is given from a valid C string.
        if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
            return None;
        }
        Some(stats.f_bavail as u64 * stats.f_frsize as u64)
    }

    pub fn version() -> Option<String> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let output = Command::new("sw_vers").arg("-productVersion").output().ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|version| !version.is_empty())
    }
}

#[cfg(windows)]
mod imp {
    use std::{os::windows::ffi::OsStrExt, path::Path, process::Command};

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    pub const NAME: &str = "Windows";

    /// Made and dropped on the UI thread, which the request belongs to.
    pub struct Awake;

    impl Awake {
        pub fn new() -> Self {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
            // SAFETY: only sets flags of the calling thread.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
            Self
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
            // SAFETY: as above, back to the default of the thread.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }

    /// Each monitor's GDI device (`\\.\DISPLAY2`) leads through the display
    /// configuration to the monitor's own name and how it is plugged in.
    pub fn screens() -> Vec<(u64, super::Screen)> {
        use windows_sys::Win32::{
            Devices::Display::*,
            Foundation::{LPARAM, RECT, TRUE},
            Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
        };
        unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> windows_sys::core::BOOL {
            // SAFETY: `list` is the Vec passed to EnumDisplayMonitors below.
            unsafe { (*(list as *mut Vec<HMONITOR>)).push(monitor) };
            TRUE
        }
        let wide = |chars: &[u16]| String::from_utf16_lossy(&chars[..chars.iter().position(|&ch| ch == 0).unwrap_or(chars.len())]);
        // SAFETY: plain Win32 queries into buffers of the sizes they are told.
        unsafe {
            let mut monitors: Vec<HMONITOR> = Vec::new();
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect), &mut monitors as *mut _ as LPARAM);
            // GDI device name to (friendly name, output technology).
            let mut targets: Vec<(String, String, i32)> = Vec::new();
            let (mut path_count, mut mode_count) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) == 0 {
                let mut paths = vec![std::mem::zeroed::<DISPLAYCONFIG_PATH_INFO>(); path_count as usize];
                let mut modes = vec![std::mem::zeroed::<DISPLAYCONFIG_MODE_INFO>(); mode_count as usize];
                if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut path_count, paths.as_mut_ptr(), &mut mode_count, modes.as_mut_ptr(), std::ptr::null_mut()) == 0 {
                    for path in &paths[..path_count as usize] {
                        let mut source: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
                        source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                        source.header.size = std::mem::size_of_val(&source) as u32;
                        source.header.adapterId = path.sourceInfo.adapterId;
                        source.header.id = path.sourceInfo.id;
                        let mut target: DISPLAYCONFIG_TARGET_DEVICE_NAME = std::mem::zeroed();
                        target.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                        target.header.size = std::mem::size_of_val(&target) as u32;
                        target.header.adapterId = path.targetInfo.adapterId;
                        target.header.id = path.targetInfo.id;
                        if DisplayConfigGetDeviceInfo(&mut source.header) == 0 && DisplayConfigGetDeviceInfo(&mut target.header) == 0 {
                            targets.push((wide(&source.viewGdiDeviceName), wide(&target.monitorFriendlyDeviceName), target.outputTechnology));
                        }
                    }
                }
            }
            monitors
                .into_iter()
                .map(|monitor| {
                    let mut info: MONITORINFOEXW = std::mem::zeroed();
                    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
                    let device = if GetMonitorInfoW(monitor, &mut info.monitorInfo) != 0 { wide(&info.szDevice) } else { String::new() };
                    let screen = targets.iter().find(|(gdi, _, _)| *gdi == device).map_or_else(super::Screen::default, |(_, name, technology)| {
                        let technology = *technology;
                        super::Screen {
                            builtin: Some(technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL || technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED || technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED),
                            name: Some(name.trim().to_string()).filter(|name| !name.is_empty()),
                            connection: match technology {
                                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI => Some("HDMI"),
                                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL => Some("DisplayPort"),
                                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI => Some("DVI"),
                                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HD15 => Some("VGA"),
                                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_MIRACAST => Some("wireless"),
                                _ => None,
                            },
                        }
                    });
                    (monitor as u64, screen)
                })
                .collect()
        }
    }

    pub fn clock() -> (u32, u32) {
        // SAFETY: GetLocalTime only fills the struct it is given.
        let mut local: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut local) };
        (local.wHour as u32, local.wMinute as u32)
    }

    pub fn free_bytes(path: &Path) -> Option<u64> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        // SAFETY: a nul-terminated path and a valid out pointer; the others may be null.
        let read = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (read != 0).then_some(free)
    }

    /// `ver` says `Microsoft Windows [Version 10.0.22631.4602]`.
    pub fn version() -> Option<String> {
        let mut command = Command::new("cmd");
        command.args(["/C", "ver"]);
        let output = build::no_window(&mut command).output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let start = text.find("Version ")? + "Version ".len();
        let version: String = text[start..].chars().take_while(|ch| ch.is_ascii_digit() || *ch == '.').collect();
        (!version.is_empty()).then_some(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_named_and_the_home_has_room() {
        assert!(system().contains(std::env::consts::ARCH));
        let home = home().unwrap();
        assert!(free_megabytes(&home).is_some_and(|free| free > 0));
    }
}
