//! WinTab 协议数位板支持（国产驱动常用；Windows Ink 未开启时 WM_POINTER 不送达）。
//! 通过窗口消息 WT_PACKET 读取压力/倾斜，与 WM_POINTER 双通道并存。

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};

/// WT_PACKET = WM_USER + WT_DEFBASE(0x7FF0)
pub const WT_PACKET: u32 = 0x400 + 0x7FF0;

const CXO_SYSTEM: u32 = 0x8000;
const CXO_MESSAGES: u32 = 0x0004;
const PK_BUTTONS: u32 = 0x0008_0000;
const PK_X: u32 = 0x0100_0000;
const PK_Y: u32 = 0x0200_0000;
const PK_NORMAL_PRESSURE: u32 = 0x0800_0000;
const PK_ORIENTATION: u32 = 0x2000_0000;
const WT_DEFBASE: u32 = 0x7FF0;

/// pktdef.h LOGCONTEXT（pack(1)）
#[repr(C, packed)]
struct LogContext {
    name: [u8; 40],
    options: u32,
    status: u32,
    locks: u32,
    msg_base: u32,
    device: u32,
    pkt_rate: u32,
    pkt_data: u32,
    pkt_mode: u32,
    move_mask: u32,
    btn_dn_mask: u32,
    btn_up_mask: u32,
    in_org_x: i32,
    in_org_y: i32,
    in_ext_x: i32,
    in_ext_y: i32,
    out_org_x: i32,
    out_org_y: i32,
    out_ext_x: i32,
    out_ext_y: i32,
}

/// 按 lcPktData 位序排列：BUTTONS, X, Y, NORMAL_PRESSURE, ORIENTATION
#[repr(C, packed)]
struct Orientation {
    azimuth: i32,
    altitude: i32,
    twist: i32,
}

#[repr(C, packed)]
struct Packet {
    buttons: u32,
    x: u32,
    y: u32,
    pressure: u32,
    orientation: Orientation,
}

static OPENED: AtomicBool = AtomicBool::new(false);
static PKT_COUNT: AtomicUsize = AtomicUsize::new(0);
/// 打开结果：0=未尝试 1=成功 2=WTInfoA 失败(无 WinTab) 3=WTOpen 失败 4=函数缺失
pub static OPEN_RESULT: AtomicUsize = AtomicUsize::new(0);
/// 坐标映射（in_org/in_ext → out_org/out_ext，用于笔位置桥接）
static MAP: Mutex<Option<[i64; 8]>> = Mutex::new(None);
static LAST_BUTTONS: AtomicUsize = AtomicUsize::new(0);

fn wintab_addr(name: &'static [u8]) -> usize {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let nd: Vec<u16> = "wintab32.dll"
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

/// 安装：查询默认上下文并打开（系统光标模式 + 消息模式）
pub fn install(hwnd: HWND) {
    if OPENED.load(Ordering::Relaxed) || OPEN_RESULT.load(Ordering::Relaxed) != 0 {
        return;
    }
    let mut lc: LogContext = unsafe { std::mem::zeroed() };
    // WTInfoA(0, 0, &lc) 填充默认值
    type I = unsafe extern "system" fn(u32, u32, *mut core::ffi::c_void) -> u32;
    let wt_info: I = unsafe { std::mem::transmute(wintab_addr(b"WTInfoA")) };
    if wt_info as usize == 0 {
        OPEN_RESULT.store(4, Ordering::Relaxed);
        return;
    }
    let ok = unsafe { wt_info(0, 0, &mut lc as *mut _ as *mut _) };
    if ok == 0 {
        OPEN_RESULT.store(2, Ordering::Relaxed);
        return; // 未安装 WinTab 驱动
    }
    lc.options |= CXO_SYSTEM | CXO_MESSAGES;
    lc.msg_base = WT_DEFBASE;
    lc.pkt_data = PK_BUTTONS | PK_X | PK_Y | PK_NORMAL_PRESSURE | PK_ORIENTATION;
    lc.move_mask = PK_X | PK_Y;
    lc.pkt_rate = 0;
    // 保存坐标映射（板面 → 屏幕）
    if let Ok(mut m) = MAP.lock() {
        *m = Some([
            lc.in_org_x as i64,
            lc.in_org_y as i64,
            lc.in_ext_x as i64,
            lc.in_ext_y as i64,
            lc.out_org_x as i64,
            lc.out_org_y as i64,
            lc.out_ext_x as i64,
            lc.out_ext_y as i64,
        ]);
    }
    type O = unsafe extern "system" fn(HWND, *const core::ffi::c_void, i32) -> isize;
    let wt_open: O = unsafe { std::mem::transmute(wintab_addr(b"WTOpenA")) };
    if wt_open as usize == 0 {
        OPEN_RESULT.store(4, Ordering::Relaxed);
        return;
    }
    let hctx = unsafe { wt_open(hwnd, &lc as *const _ as *const _, 1) };
    if hctx != 0 {
        OPENED.store(true, Ordering::Relaxed);
        OPEN_RESULT.store(1, Ordering::Relaxed);
    } else {
        OPEN_RESULT.store(3, Ordering::Relaxed);
    }
}

/// 处理 WT_PACKET 消息：l = HCTX，w = 序列号
pub fn handle_packet(l: LPARAM, w: WPARAM) {
    if !OPENED.load(Ordering::Relaxed) {
        return;
    }
    type F = unsafe extern "system" fn(isize, u32, *mut core::ffi::c_void) -> i32;
    let wt_packet: F = unsafe { std::mem::transmute(wintab_addr(b"WTPacket")) };
    if wt_packet as usize == 0 {
        return;
    }
    let mut pkt: Packet = unsafe { std::mem::zeroed() };
    let ok = unsafe { wt_packet(l as isize, w as u32, &mut pkt as *mut _ as *mut _) };
    if ok == 0 {
        return;
    }
    PKT_COUNT.fetch_add(1, Ordering::Relaxed);
    let pressure = (pkt.pressure as f32 / 1024.0).clamp(0.0, 1.0);
    let az_deg = pkt.orientation.azimuth as f32 / 10.0;
    let alt_deg = pkt.orientation.altitude as f32 / 10.0;
    let elev = (90.0 - alt_deg).clamp(-60.0, 60.0);
    let tx = az_deg.to_radians().sin() * elev;
    let ty = az_deg.to_radians().cos() * elev;
    crate::pen::update(pressure, tx.clamp(-90.0, 90.0), ty.clamp(-90.0, 90.0), true);

    // 笔位置桥接：板面坐标 → 屏幕坐标 → 移动系统光标（界面库只认鼠标）
    if let Ok(m) = MAP.lock() {
        if let Some(map) = *m {
            let map_pt = |v: u32, org: i64, ext: i64, out_org: i64, out_ext: i64| -> i64 {
                if ext <= 0 {
                    return 0;
                }
                out_org + (v as i64 - org) * out_ext / ext
            };
            let sx = map_pt(pkt.x, map[0], map[2], map[4], map[6]);
            let sy = map_pt(pkt.y, map[1], map[3], map[5], map[7]);
            if sx >= -30000 && sy >= -30000 && sx <= 30000 && sy <= 30000 {
                unsafe {
                    set_cursor_pos(sx as i32, sy as i32);
                }
            }
            // 按键桥接：bit0 = 笔尖
            let btn = (pkt.buttons & 0x01) != 0;
            let last = LAST_BUTTONS.load(Ordering::Relaxed) & 0x01 != 0;
            if btn != last {
                LAST_BUTTONS.store(pkt.buttons as usize, Ordering::Relaxed);
                unsafe {
                    if btn {
                        mouse_event(0x0002, 0, 0); // LEFTDOWN
                    } else {
                        mouse_event(0x0004, 0, 0); // LEFTUP
                    }
                }
            }
        }
    }
}

fn wintab_dll_addr(name: &'static [u8]) -> usize {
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

unsafe fn set_cursor_pos(x: i32, y: i32) {
    type F = unsafe extern "system" fn(i32, i32) -> i32;
    static FN: std::sync::OnceLock<F> = std::sync::OnceLock::new();
    let f = *FN.get_or_init(|| std::mem::transmute(wintab_dll_addr(b"SetCursorPos")));
    if f as usize != 0 {
        f(x, y);
    }
}

unsafe fn mouse_event(flags: u32, dx: i32, dy: i32) {
    type F = unsafe extern "system" fn(u32, i32, i32, u32, usize) -> ();
    static FN: std::sync::OnceLock<F> = std::sync::OnceLock::new();
    let f = *FN.get_or_init(|| std::mem::transmute(wintab_dll_addr(b"mouse_event")));
    if f as usize != 0 {
        f(flags, dx, dy, 0, 0);
    }
}

/// 诊断统计：(是否已打开 WinTab 上下文, 收到的包数)
pub fn stats() -> (bool, usize) {
    (OPENED.load(Ordering::Relaxed), PKT_COUNT.load(Ordering::Relaxed))
}
