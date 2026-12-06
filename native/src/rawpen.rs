//! Raw Input 笔检测（RIDEV_INPUTSINK：不受前台/命中测试影响，始终接收）
//! 1) 后台线程轮询主窗口句柄 → 注册数字化器用法页
//! 2) UI 线程把句柄取走挂载窗口子类（SetWindowSubclass 必须在窗口线程调用）
//! 3) 子类收到 WM_INPUT → 解析 HID 报文（压力/位置）→ 供画笔使用

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

#[repr(C)]
struct RawInputDevice {
    usage_page: u16,
    usage: u16,
    flags: u32,
    hwnd_target: isize,
}

#[repr(C)]
struct RawInputHeader {
    dw_type: u32,
    dw_size: u32,
    h_device: isize,
    w_param: usize,
}

/// 注册结果：0=未注册 1=成功 2=失败
static REG_OK: AtomicUsize = AtomicUsize::new(0);
static COUNT_HID: AtomicUsize = AtomicUsize::new(0);
static COUNT_OTHER: AtomicUsize = AtomicUsize::new(0);
static LAST_REPORT: Mutex<String> = Mutex::new(String::new());

/// 主窗口句柄（后台线程查到后供 UI 线程挂子类）
pub static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);

/// 解析出的压力/位置
static PEN_PRESSURE_BITS: AtomicUsize = AtomicUsize::new(0);
static PEN_X: AtomicUsize = AtomicUsize::new(0);
static PEN_Y: AtomicUsize = AtomicUsize::new(0);
static PEN_SEQ: AtomicUsize = AtomicUsize::new(0);
/// 观测到的最大原始压力（自校准用）
static MAX_RAW_PRESSURE: AtomicUsize = AtomicUsize::new(0);
/// 最近一次原始压力（调试）
static LAST_RAW_PRESSURE: AtomicUsize = AtomicUsize::new(0);
static LAST_MS: AtomicU64 = AtomicU64::new(0);
/// 压感曲线指数（由 UI 设置）
static GAMMA_BITS: AtomicUsize = AtomicUsize::new(0);

/// 设置压感曲线指数（0.4 灵敏 ~ 1.5 平缓）
pub fn set_gamma(g: f32) {
    GAMMA_BITS.store(g.clamp(0.2, 3.0).to_bits() as usize, Ordering::Relaxed);
}

fn gamma() -> f32 {
    let bits = GAMMA_BITS.load(Ordering::Relaxed) as u32;
    let g = f32::from_bits(bits);
    if g > 0.01 {
        g
    } else {
        0.75
    }
}

fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("F:\\temp\\rawpen.log")
    {
        let _ = writeln!(f, "{msg}");
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 后台安装：等窗口就绪 → 记录句柄 → 注册 Raw Input
pub fn install_async() {
    static STARTED: AtomicUsize = AtomicUsize::new(0);
    if STARTED.swap(1, Ordering::Relaxed) != 0 {
        return;
    }
    std::thread::Builder::new()
        .name("rawpen-init".into())
        .spawn(|| loop {
            let h = crate::pen::main_window();
            if h != 0 {
                MAIN_HWND.store(h as usize, Ordering::Relaxed);
                if REG_OK.load(Ordering::Relaxed) != 1 {
                    register(h);
                }
                if REG_OK.load(Ordering::Relaxed) == 1 {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        })
        .ok();
}

#[allow(dead_code)]
pub fn register_on(hwnd: isize) {
    register(hwnd);
}

fn register(hwnd: isize) {
    unsafe {
        let lib = LoadLibraryA(b"user32.dll\0".as_ptr());
        if lib.is_null() {
            return;
        }
        // 注意：RegisterRawInputDevices 是 3 个参数（第三是 cbSize）
        type Reg = unsafe extern "system" fn(*const RawInputDevice, u32, u32) -> i32;
        let Some(p) = GetProcAddress(lib, b"RegisterRawInputDevices\0".as_ptr()) else {
            return;
        };
        let reg: Reg = std::mem::transmute(p);
        let mut ok_count = 0;
        for (page, usage) in [
            (0x0Du16, 0x02u16), // 数字化器-笔
            (0x0Du16, 0x04u16), // 数字化器-触摸屏
            (0x0Du16, 0x01u16), // 数字化器-指针
            (0x0Du16, 0x05u16), // 数字化器-触摸板
            (0xFF0Au16, 0x01u16), // 厂商自定义集合（可能含压力）
        ] {
            let dev = RawInputDevice {
                usage_page: page,
                usage,
                flags: 0x0100, // RIDEV_INPUTSINK
                hwnd_target: hwnd,
            };
            let ok = reg(
                &dev as *const RawInputDevice,
                1,
                std::mem::size_of::<RawInputDevice>() as u32,
            );
            let err = GetLastError();
            log(&format!(
                "注册 page=0x{page:04X} usage=0x{usage:02X} -> {ok} err={err}"
            ));
            if ok != 0 {
                ok_count += 1;
            }
        }
        REG_OK.store(if ok_count > 0 { 1 } else { 2 }, Ordering::Relaxed);
        log(&format!("注册完成：{ok_count} 个用法页，hwnd={hwnd}"));
        dump_devices();
    }
}

/// 处理 WM_INPUT（由 pen 窗口子类转发）
pub fn handle_wm_input(lparam: isize) {
    static ENTRY: AtomicUsize = AtomicUsize::new(0);
    let ec = ENTRY.fetch_add(1, Ordering::Relaxed);
    if ec < 6 {
        log(&format!("handle_wm_input 被调用 #{ec} lparam={lparam}"));
    }
    unsafe {
        let lib = LoadLibraryA(b"user32.dll\0".as_ptr());
        if lib.is_null() {
            return;
        }
        type GetData = unsafe extern "system" fn(isize, u32, *mut core::ffi::c_void, *mut u32, u32) -> u32;
        let Some(p) = GetProcAddress(lib, b"GetRawInputData\0".as_ptr()) else {
            return;
        };
        let get: GetData = std::mem::transmute(p);
        const RID_INPUT: u32 = 0x1000_0003;
        let hdr_size = std::mem::size_of::<RawInputHeader>() as u32;
        // ① 先以 pData=NULL 查询所需大小（官方规范）
        let mut size: u32 = 0;
        let rc0 = get(lparam, RID_INPUT, std::ptr::null_mut(), &mut size, hdr_size);
        if rc0 == u32::MAX || size == 0 || size > 16384 {
            static FAILS: AtomicUsize = AtomicUsize::new(0);
            if FAILS.fetch_add(1, Ordering::Relaxed) < 5 {
                log(&format!("大小查询失败 rc=0x{rc0:X} size={size}"));
            }
            return;
        }
        // ② 整体读取
        let mut buf = vec![0u8; size as usize];
        let rc1 = get(
            lparam,
            RID_INPUT,
            buf.as_mut_ptr() as *mut _,
            &mut size,
            hdr_size,
        );
        if rc1 == u32::MAX {
            log("读取失败");
            return;
        }
        let hdr: RawInputHeader = std::ptr::read_unaligned(buf.as_ptr() as *const RawInputHeader);        // dwType: 0=mouse 1=keyboard 2=HID
        let total = COUNT_HID.load(Ordering::Relaxed) + COUNT_OTHER.load(Ordering::Relaxed);
        if total < 12 {
            // RAWMOUSE 细节：usFlags@20, ulExtraInformation/ui32@24, lLastX@28, lLastY@32
            let mut detail = String::new();
            if hdr.dw_type == 0 && buf.len() >= 36 {
                let us_flags = u16::from_le_bytes([buf[20], buf[21]]);
                let extra = u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]);
                let lx = i32::from_le_bytes([buf[28], buf[29], buf[30], buf[31]]);
                let ly = i32::from_le_bytes([buf[32], buf[33], buf[34], buf[35]]);
                detail = format!(" RAWMOUSE flags=0x{us_flags:04X} extra=0x{extra:08X} lx={lx} ly={ly}");
            }
            log(&format!("WM_INPUT dwType={}{detail}", hdr.dw_type));
        }
        if hdr.dw_type != 2 {
            COUNT_OTHER.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let n = COUNT_HID.fetch_add(1, Ordering::Relaxed);
        let off = hdr_size as usize;
        if buf.len() < off + 9 {
            return;
        }
        let size_hid = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
        let data = &buf[off + 8..];
        let hex: String = data
            .iter()
            .take(24)
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        if let Ok(mut l) = LAST_REPORT.lock() {
            *l = format!("sizeHid={size_hid} [{hex}]");
        }
        // HIDDUMP：完整报文记录（诊断用，最多 300 条）
        {
            static DUMP_N: AtomicUsize = AtomicUsize::new(0);
            let dn = DUMP_N.fetch_add(1, Ordering::Relaxed);
            if dn < 300 && std::env::var_os("MENGAYING_DEBUG").is_some() {
                let all_hex: String = data
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                log(&format!(
                    "HIDDUMP #{} sizeHid={} count={} data=[{}]",
                    dn, size_hid, buf[off + 4], all_hex
                ));
            }
        }
        // 解析：[按键, Xlo, Xhi, Ylo, Yhi, Plo, Phi, ...]
        // Vendor 12-byte report: [0]=ID [1]=flags [2..4]=X [4..6]=Y [6..8]=pressure [8]=tiltX [9]=tiltY
        // Digitizer 10-byte report: position only (no pressure)
        if data.len() >= 12 {
            let press = u16::from_le_bytes([data[6], data[7]]) as u32;
            let x = u16::from_le_bytes([data[2], data[3]]) as u32;
            let y = u16::from_le_bytes([data[4], data[5]]) as u32;
            let prev_max = MAX_RAW_PRESSURE.load(Ordering::Relaxed);
            if press as usize > prev_max {
                MAX_RAW_PRESSURE.store(press as usize, Ordering::Relaxed);
            }
            let max_seen = MAX_RAW_PRESSURE.load(Ordering::Relaxed).max(3072) as f32;
            LAST_RAW_PRESSURE.store(press as usize, Ordering::Relaxed);
            let linear = (press as f32 / max_seen).clamp(0.0, 1.0);
            let curved = linear.powf(gamma());
            let prev = f32::from_bits(PEN_PRESSURE_BITS.load(Ordering::Relaxed) as u32);
            let norm = if prev > 0.0 { prev * 0.4 + curved * 0.6 } else { curved };
            PEN_PRESSURE_BITS.store(norm.clamp(0.0, 1.0).to_bits() as usize, Ordering::Relaxed);
            PEN_X.store(x as usize, Ordering::Relaxed);
            PEN_Y.store(y as usize, Ordering::Relaxed);
            PEN_SEQ.fetch_add(1, Ordering::Relaxed);
            LAST_MS.store(now_ms(), Ordering::Relaxed);
            static LOGC: AtomicUsize = AtomicUsize::new(0);
            let should_log = press > 0 && LOGC.fetch_add(1, Ordering::Relaxed) < 120;
            if should_log {
                log(&format!(
                    "#{n} VENDOR press={press} max={max_seen:.0} norm={norm:.3} data=[{}]",
                    data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
                ));
            }
        } else if data.len() >= 8 {
        } else if data.len() >= 8 {
            let x = u16::from_le_bytes([data[2], data[3]]) as u32;
            let y = u16::from_le_bytes([data[4], data[5]]) as u32;
            PEN_X.store(x as usize, Ordering::Relaxed);
            PEN_Y.store(y as usize, Ordering::Relaxed);
            if n < 20 {
                log(&format!("#{n} DIGITIZER x={x} y={y} (no pressure)"));
            }
        }
    }
}

/// 压力采样：(有效, 压力 0..1)
pub fn pen_pressure() -> (bool, f32) {
    if PEN_SEQ.load(Ordering::Relaxed) == 0 {
        return (false, 0.0);
    }
    let last = LAST_MS.load(Ordering::Relaxed);
    if last == 0 || now_ms().saturating_sub(last) > 400 {
        return (false, 0.0);
    }
    let bits = PEN_PRESSURE_BITS.load(Ordering::Relaxed) as u32;
    (true, f32::from_bits(bits).clamp(0.0, 1.0))
}

/// 压感诊断：(最近原始压力, 观测最大, 归一化压力)
pub fn pressure_debug() -> (u32, u32, f32) {
    let max = MAX_RAW_PRESSURE.load(Ordering::Relaxed) as u32;
    let ms = LAST_MS.load(Ordering::Relaxed);
    let now = now_ms();
    // 超过 400ms 没有新报文 → 笔已离开，原始值归零（避免"一直涨"的错觉）
    let fresh = ms != 0 && now.saturating_sub(ms) <= 400;
    if !fresh {
        return (0, max, 0.0);
    }
    let last = LAST_RAW_PRESSURE.load(Ordering::Relaxed) as u32;
    let bits = PEN_PRESSURE_BITS.load(Ordering::Relaxed) as u32;
    (last, max, f32::from_bits(bits))
}

/// 重置压感自校准
pub fn reset_calibration() {
    MAX_RAW_PRESSURE.store(0, Ordering::Relaxed);
}

/// (注册结果, HID 报文数, 其他报文数)
pub fn stats() -> (usize, usize, usize) {
    (
        REG_OK.load(Ordering::Relaxed),
        COUNT_HID.load(Ordering::Relaxed),
        COUNT_OTHER.load(Ordering::Relaxed),
    )
}

/// 诊断：枚举 Raw Input 设备与其 HID 顶层用法（写入日志）
pub fn dump_devices() {
    use std::ffi::c_void;
    unsafe {
        #[repr(C)]
        struct RawInputDeviceList {
            h_device: isize,
            dw_type: u32,
        }
        #[repr(C)]
        struct HidCaps {
            usage: u16,
            usage_page: u16,
            input_report_byte_length: u16,
            output_report_byte_length: u16,
            feature_report_byte_length: u16,
            reserved: [u16; 17],
            link_collection_nodes: [u16; 20],
            number_link_collection_nodes: u16,
        }
        type GetList = unsafe extern "system" fn(*mut RawInputDeviceList, *mut u32, u32) -> u32;
        type GetName = unsafe extern "system" fn(isize, u32, *mut c_void, *mut u32) -> u32;
        let user32 = LoadLibraryA(b"user32.dll\0".as_ptr());
        let kernel32 = LoadLibraryA(b"kernel32.dll\0".as_ptr());
        let hid = LoadLibraryA(b"hid.dll\0".as_ptr());
        if user32.is_null() || kernel32.is_null() {
            log("dump_devices: 库加载失败");
            return;
        }
        let Some(gl_p) = GetProcAddress(user32, b"GetRawInputDeviceList\0".as_ptr()) else {
            return;
        };
        let Some(gn_p) = GetProcAddress(user32, b"GetRawInputDeviceInfoA\0".as_ptr()) else {
            return;
        };
        let Some(cf_p) = GetProcAddress(kernel32, b"CreateFileW\0".as_ptr()) else {
            return;
        };
        let Some(ch_p) = GetProcAddress(kernel32, b"CloseHandle\0".as_ptr()) else {
            return;
        };
        type CreateFile = unsafe extern "system" fn(
            *const u16,
            u32,
            u32,
            *mut c_void,
            u32,
            u32,
            isize,
        ) -> isize;
        type CloseHandle = unsafe extern "system" fn(isize) -> i32;
        let get_list: GetList = std::mem::transmute(gl_p);
        let get_name: GetName = std::mem::transmute(gn_p);
        let create_file: CreateFile = std::mem::transmute(cf_p);
        let close_handle: CloseHandle = std::mem::transmute(ch_p);
        let mut count: u32 = 0;
        get_list(
            std::ptr::null_mut(),
            &mut count,
            std::mem::size_of::<RawInputDeviceList>() as u32,
        );
        if count == 0 || count > 64 {
            log(&format!("设备枚举异常 count={count}"));
            return;
        }
        let mut list: Vec<RawInputDeviceList> = Vec::with_capacity(count as usize);
        for _ in 0..count {
            list.push(RawInputDeviceList {
                h_device: 0,
                dw_type: 0,
            });
        }
        let n = get_list(
            list.as_mut_ptr(),
            &mut count,
            std::mem::size_of::<RawInputDeviceList>() as u32,
        );
        log(&format!("RawInput 设备数: {n}"));
        for (i, d) in list.iter().enumerate() {
            let mut len: u32 = 0;
            get_name(d.h_device, 0x2000_0007, std::ptr::null_mut(), &mut len);
            let mut name_buf = vec![0u8; (len + 2) as usize];
            let mut got = len;
            get_name(
                d.h_device,
                0x2000_0007,
                name_buf.as_mut_ptr() as *mut c_void,
                &mut got,
            );
            let name_end = name_buf.iter().position(|&b| b == 0).unwrap_or(0);
            let name = String::from_utf8_lossy(&name_buf[..name_end]).into_owned();
            let mut line = format!("设备#{i} type={} name={}", d.dw_type, name);
            if !hid.is_null() && !name.is_empty() {
                let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                let h = create_file(
                    wide.as_ptr(),
                    0,
                    0x0000_0001 | 0x0000_0002,
                    std::ptr::null_mut(),
                    3,
                    0,
                    0,
                );
                if h != -1 && h != 0 {
                    type GetPrep = unsafe extern "system" fn(isize, *mut *mut c_void) -> i32;
                    type GetCaps = unsafe extern "system" fn(*mut c_void, *mut HidCaps) -> i32;
                    type FreePrep = unsafe extern "system" fn(*mut c_void) -> i32;
                    if let (Some(gp), Some(gc), Some(fp)) = (
                        GetProcAddress(hid, b"HidD_GetPreparsedData\0".as_ptr()),
                        GetProcAddress(hid, b"HidP_GetCaps\0".as_ptr()),
                        GetProcAddress(hid, b"HidD_FreePreparsedData\0".as_ptr()),
                    ) {
                        let get_prep: GetPrep = std::mem::transmute(gp);
                        let get_caps: GetCaps = std::mem::transmute(gc);
                        let free_prep: FreePrep = std::mem::transmute(fp);
                        let mut prep: *mut c_void = std::ptr::null_mut();
                        if get_prep(h, &mut prep) != 0 && !prep.is_null() {
                            let mut caps: HidCaps = std::mem::zeroed();
                            if get_caps(prep, &mut caps) != 0 {
                                line.push_str(&format!(
                                    " [HID usagePage=0x{:04X} usage=0x{:02X} inLen={}]",
                                    caps.usage_page, caps.usage, caps.input_report_byte_length
                                ));
                            }
                            free_prep(prep);
                        }
                    }
                    close_handle(h);
                }
            }
            log(&line);
        }
    }
}
