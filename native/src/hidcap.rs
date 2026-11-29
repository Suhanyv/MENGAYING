//! HID 原始输入抓包：枚举数位板的 HID 顶层集合（SetupAPI + HidP），
//! 按真实 UsagePage/Usage 精确注册 RawInput，原始报文写日志（反解析压感用）

use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps, HIDP_CAPS,
};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::core::GUID;

const RIDEV_INPUTSINK: u32 = 0x0000_0100;
const RID_INPUT: u32 = 0x1000_0003;
const RIM_TYPEHID: u32 = 2;

static REPORT_COUNT: AtomicUsize = AtomicUsize::new(0);
static DONE: AtomicUsize = AtomicUsize::new(0);

const GUID_HID: GUID = GUID {
    data1: 0x4D1E55B2,
    data2: 0xF16F,
    data3: 0x11CF,
    data4: [0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30],
};

#[repr(C)]
struct RawInputDevice {
    usage_page: u16,
    usage: u16,
    flags: u32,
    hwnd_target: windows_sys::Win32::Foundation::HWND,
}

#[repr(C)]
struct RawInputHeader {
    dw_type: u32,
    dw_size: u32,
    h_device: isize,
    w_param: usize,
}

#[repr(C)]
struct RawInputHid {
    dw_size_hid: u32,
    dw_count: u32,
}

fn user32_addr(name: &'static [u8]) -> usize {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let nd: Vec<u16> = "user32.dll"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let h = LoadLibraryW(nd.as_ptr());
        if h.is_null() {
            return 0;
        }
        let cname = name
            .iter()
            .copied()
            .chain(std::iter::once(0))
            .collect::<Vec<u8>>();
        GetProcAddress(h, cname.as_ptr()).map(|f| f as usize).unwrap_or(0)
    }
}

/// CreateFileW（windows-sys 0.59 移除，动态加载 kernel32）
fn create_file_w(path: &[u16]) -> *mut core::ffi::c_void {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let nd: Vec<u16> = "kernel32.dll"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let h = LoadLibraryW(nd.as_ptr());
        if h.is_null() {
            return std::ptr::null_mut();
        }
        let cname = b"CreateFileW\0";
        let f = GetProcAddress(h, cname.as_ptr()).map(|f| f as usize).unwrap_or(0);
        if f == 0 {
            return std::ptr::null_mut();
        }
        type F = unsafe extern "system" fn(
            *const u16,
            u32,
            u32,
            *mut core::ffi::c_void,
            u32,
            u32,
            *mut core::ffi::c_void,
        ) -> *mut core::ffi::c_void;
        let cf: F = std::mem::transmute(f);
        cf(path.as_ptr(), 0, 3, std::ptr::null_mut(), 3, 0, std::ptr::null_mut())
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 枚举 VID_28BD 的所有 HID 集合 → 记录 (page, usage) → 精确注册
pub fn install(hwnd: windows_sys::Win32::Foundation::HWND) {
    if DONE.swap(1, Ordering::Relaxed) != 0 {
        return;
    }
    let mut regs: Vec<RawInputDevice> = Vec::new();
    let mut caps_log = String::new();

    unsafe {
        let dev_set: HDEVINFO = SetupDiGetClassDevsW(
            &GUID_HID,
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if dev_set == -1 {
            return;
        }
        let mut idx = 0u32;
        loop {
            let mut did: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            did.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(dev_set, std::ptr::null_mut(), &GUID_HID, idx, &mut did) == 0 {
                break;
            }
            idx += 1;
            // 取路径大小
            let mut needed: u32 = 0;
            SetupDiGetDeviceInterfaceDetailW(dev_set, &did, std::ptr::null_mut(), 0, &mut needed, std::ptr::null_mut());
            if needed == 0 || needed > 4096 {
                continue;
            }
            let mut buf: Vec<u8> = vec![0; needed as usize];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                dev_set,
                &did,
                detail,
                needed,
                &mut needed,
                std::ptr::null_mut(),
            ) == 0
            {
                continue;
            }
            let path = std::slice::from_raw_parts((*detail).DevicePath.as_ptr(), (needed as usize / 2).min(512));
            let path_str = String::from_utf16_lossy(&path[..path.iter().position(|&c| c == 0).unwrap_or(path.len())]);
            // 只关心 UGEE 数位板
            if !path_str.to_uppercase().contains("VID_28BD") {
                // 临时：也记录其他设备（调试枚举是否工作）
                caps_log.push_str(&format!("(其他) {path_str}\n"));
                continue;
            }
            // 打开并读 HID 能力（顶层集合 UsagePage/Usage）
            let handle = create_file_w(&(*detail).DevicePath);
            if !handle.is_null() {
                let mut pdata: isize = 0;
                if HidD_GetPreparsedData(handle, &mut pdata) != 0 && pdata != 0 {
                    let mut caps: HIDP_CAPS = std::mem::zeroed();
                    if HidP_GetCaps(pdata, &mut caps) == 0 {
                        caps_log.push_str(&format!(
                            "page=0x{:04X} usage=0x{:04X} path={path_str}\n",
                            caps.UsagePage, caps.Usage
                        ));
                        if path_str.to_uppercase().contains("VID_28BD") {
                            regs.push(RawInputDevice {
                                usage_page: caps.UsagePage,
                                usage: caps.Usage,
                                flags: RIDEV_INPUTSINK,
                                hwnd_target: hwnd,
                            });
                        }
                    }
                    HidD_FreePreparsedData(pdata);
                } else {
                    caps_log.push_str(&format!("(无法打开) path={path_str}\n"));
                }
                CloseHandle(handle);
            }
        }
        SetupDiDestroyDeviceInfoList(dev_set);
    }
    let _ = std::fs::write("F:\\temp\\hid-caps.log", caps_log);

    type F = unsafe extern "system" fn(*const RawInputDevice, u32) -> i32;
    let reg: F = unsafe { std::mem::transmute(user32_addr(b"RegisterRawInputDevices")) };
    if reg as usize != 0 && !regs.is_empty() {
        unsafe {
            let _ = reg(regs.as_ptr(), regs.len() as u32);
        }
    }
}

/// WM_INPUT 处理：提取 HID 报文并写日志
pub fn handle_msg(lparam: isize) {
    unsafe {
        type G = unsafe extern "system" fn(isize, u32, *mut core::ffi::c_void, *mut u32, u32) -> u32;
        let get: G = std::mem::transmute(user32_addr(b"GetRawInputData"));
        if get as usize == 0 {
            return;
        }
        let mut size: u32 = 0;
        let mut header: RawInputHeader = std::mem::zeroed();
        let mut hdr_size: u32 = std::mem::size_of::<RawInputHeader>() as u32;
        if get(
            lparam,
            RID_INPUT,
            &mut header as *mut _ as *mut _,
            &mut hdr_size,
            std::mem::size_of::<RawInputHeader>() as u32,
        ) == u32::MAX
        {
            return;
        }
        if header.dw_type != RIM_TYPEHID {
            return;
        }
        let _ = get(
            lparam,
            RID_INPUT,
            std::ptr::null_mut(),
            &mut size,
            std::mem::size_of::<RawInputHeader>() as u32,
        );
        if size == 0 || size > 4096 {
            return;
        }
        let mut buf = vec![0u8; size as usize];
        if get(
            lparam,
            RID_INPUT,
            buf.as_mut_ptr() as *mut _,
            &mut size,
            std::mem::size_of::<RawInputHeader>() as u32,
        ) == u32::MAX
        {
            return;
        }
        let hid = &*(buf.as_ptr() as *const RawInputHid);
        let count = hid.dw_count.min(32) as usize;
        let data_ptr = buf.as_ptr().add(std::mem::size_of::<RawInputHid>());
        let data = std::slice::from_raw_parts(data_ptr, count);
        let n = REPORT_COUNT.fetch_add(1, Ordering::Relaxed);
        if n < 60 || n % 16 == 0 {
            let hex: String = data
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("F:\\temp\\hid-reports.log")
            {
                let _ = writeln!(f, "#{n} size={} data=[{hex}]", hid.dw_size_hid);
            }
        }
    }
}

pub fn stats() -> usize {
    REPORT_COUNT.load(Ordering::Relaxed)
}
