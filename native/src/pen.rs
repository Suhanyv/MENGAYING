//! 数位板笔输入：WH_GETMESSAGE 钩子捕获 WM_POINTER 消息，读取压力/倾斜。
//! 在主线程安装（egui 消息泵所在线程），无额外线程与消息循环。

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerPenInfo, GetPointerType, POINTER_FLAG_INCONTACT, POINTER_PEN_INFO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowsHookExW, MSG, PT_PEN, WH_GETMESSAGE, WM_POINTERDOWN, WM_POINTERUPDATE, WM_POINTERUP,
};
#[allow(unused_imports)]
use windows_sys::Win32::UI::WindowsAndMessaging::POINTER_INPUT_TYPE;

/// CallNextHookExW（windows-sys 未导出，动态加载 user32.dll）
fn call_next_hook(hook: isize, code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    type F = unsafe extern "system" fn(isize, i32, WPARAM, LPARAM) -> LRESULT;
    static FN: OnceLock<F> = OnceLock::new();
    let f = *FN.get_or_init(|| unsafe {
        let name: Vec<u16> = "user32.dll".encode_utf16().chain(std::iter::once(0)).collect();
        let m = LoadLibraryW(name.as_ptr());
        let proc_name = c"CallNextHookExW".as_ptr() as *const u8;
        let proc = GetProcAddress(m, proc_name);
        std::mem::transmute(proc)
    });
    unsafe { f(hook, code, wparam, lparam) }
}

#[derive(Clone, Copy, Default)]
pub struct PenSample {
    pub pressure: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub in_contact: bool,
    pub last_ts: u64,
}

pub struct PenState {
    pub sample: PenSample,
    pub seen: bool,
}

static PEN: Mutex<PenState> = Mutex::new(PenState {
    sample: PenSample {
        pressure: 0.0,
        tilt_x: 0.0,
        tilt_y: 0.0,
        in_contact: false,
        last_ts: 0,
    },
    seen: false,
});
static HOOK: Mutex<Option<isize>> = Mutex::new(None);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

unsafe extern "system" fn pen_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg_code = wparam as u32;
        if matches!(msg_code, WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP) {
            let msg = &*(lparam as *const MSG);
            let pid = msg.wParam as u32;
            if (1..0xFFFF).contains(&pid) {
                let mut t: POINTER_INPUT_TYPE = 0;
                if GetPointerType(pid, &mut t) != 0 && t == PT_PEN {
                    let mut info: POINTER_PEN_INFO = std::mem::zeroed();
                    if GetPointerPenInfo(pid, &mut info) != 0 {
                        if let Ok(mut st) = PEN.lock() {
                            st.sample.pressure = (info.pressure as f32 / 1024.0).clamp(0.0, 1.0);
                            st.sample.tilt_x = info.tiltX as f32;
                            st.sample.tilt_y = info.tiltY as f32;
                            st.sample.in_contact =
                                (info.pointerInfo.pointerFlags & POINTER_FLAG_INCONTACT) != 0;
                            st.sample.last_ts = now_ms();
                            st.seen = true;
                        }
                    }
                }
            }
        }
    }
    call_next_hook(0, code, wparam, lparam)
}

/// 在主线程安装钩子（进程生命周期内有效）
pub fn install() {
    let mut h = HOOK.lock().unwrap();
    if h.is_none() {
        unsafe {
            let hook = SetWindowsHookExW(
                WH_GETMESSAGE,
                Some(pen_hook),
                std::ptr::null_mut() as HINSTANCE,
                GetCurrentThreadId(),
            );
            if !hook.is_null() {
                *h = Some(hook as isize);
            }
        }
    }
}

/// 读取当前笔状态：pen_active = 最近 3 秒内有笔事件
pub fn sample() -> (bool, PenSample) {
    if let Ok(st) = PEN.lock() {
        let now = now_ms();
        let fresh = now.saturating_sub(st.sample.last_ts) < 3000;
        (st.seen && fresh, st.sample)
    } else {
        (false, PenSample::default())
    }
}

/// 进程退出时卸载（可选）
#[allow(dead_code)]
pub fn uninstall() {
    let mut h = HOOK.lock().unwrap();
    if let Some(_hook) = h.take() {
        // 卸载钩子同样动态加载（windows-sys 未导出）
        type F = unsafe extern "system" fn(isize) -> i32;
        static FN: OnceLock<F> = OnceLock::new();
        let f = *FN.get_or_init(|| unsafe {
            let name: Vec<u16> = "user32.dll".encode_utf16().chain(std::iter::once(0)).collect();
            let m = LoadLibraryW(name.as_ptr());
            std::mem::transmute(GetProcAddress(m, c"UnhookWindowsHookExW".as_ptr() as *const u8))
        });
        unsafe {
            let _ = f(_hook);
        }
    }
}
