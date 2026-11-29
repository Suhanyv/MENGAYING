//! MENGAYING 桌面壳：文件读写、外部 API 代理、设置存储

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;

// ================= 文件读写 =================

#[tauri::command]
fn read_file_bytes(path: String) -> Result<String, String> {
    let bytes = fs::read(&path).map_err(|e| format!("读取文件失败: {e}"))?;
    Ok(B64.encode(&bytes))
}

#[tauri::command]
fn write_file_bytes(path: String, data_base64: String) -> Result<(), String> {
    let bytes = B64
        .decode(data_base64)
        .map_err(|e| format!("数据解码失败: {e}"))?;
    write_file_raw(path, bytes)
}

/// 原始字节写入（前端直接传二进制，避免大文件 base64 编码阻塞主线程）
#[tauri::command]
fn write_file_raw(path: String, data: Vec<u8>) -> Result<(), String> {
    if let Some(parent) = PathBuf::from(&path).parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    fs::write(&path, data).map_err(|e| format!("写入文件失败: {e}"))
}

#[tauri::command]
fn file_exists(path: String) -> bool {
    PathBuf::from(&path).exists()
}

#[tauri::command]
fn delete_file(path: String) -> Result<(), String> {
    if !PathBuf::from(&path).exists() {
        return Ok(());
    }
    fs::remove_file(&path).map_err(|e| format!("删除文件失败: {e}"))
}

#[tauri::command]
fn append_file(path: String, data_base64: String) -> Result<(), String> {
    use std::io::Write;
    let bytes = B64
        .decode(data_base64)
        .map_err(|e| format!("数据解码失败: {e}"))?;
    if let Some(parent) = PathBuf::from(&path).parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("打开文件失败: {e}"))?;
    f.write_all(&bytes).map_err(|e| format!("写入文件失败: {e}"))
}

// ================= 外部 API 代理 =================

#[derive(serde::Deserialize)]
struct ApiRequest {
    url: String,
    method: String,
    headers: HashMap<String, String>,
    body_base64: Option<String>,
    timeout_secs: Option<u64>,
}

#[derive(serde::Serialize)]
struct ApiResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body_base64: String,
    ok: bool,
    error: Option<String>,
}

#[tauri::command]
async fn api_request(req: ApiRequest) -> Result<ApiResponse, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(req.timeout_secs.unwrap_or(120).clamp(1, 600)))
        .build()
        .map_err(|e| e.to_string())?;
    let method = match req.method.to_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "DELETE" => reqwest::Method::DELETE,
        "PATCH" => reqwest::Method::PATCH,
        _ => return Err("不支持的 HTTP 方法".into()),
    };
    let mut rb = client.request(method, &req.url);
    for (k, v) in &req.headers {
        rb = rb.header(k, v);
    }
    if let Some(b) = &req.body_base64 {
        let bytes = B64.decode(b).map_err(|e| format!("请求体解码失败: {e}"))?;
        rb = rb.body(bytes);
    }
    match rb.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let headers = resp
                .headers()
                .iter()
                .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
                .collect();
            match resp.bytes().await {
                Ok(body) => Ok(ApiResponse {
                    status,
                    headers,
                    body_base64: B64.encode(&body),
                    ok: status >= 200 && status < 300,
                    error: None,
                }),
                Err(e) => Err(format!("读取响应失败: {e}")),
            }
        }
        Err(e) => Err(format!("请求失败: {e}")),
    }
}

// ================= 设置存储（自适应数据目录） =================

/// 数据目录：优先 F:\MENGAYINGData（开发机），不可用则回退 %LOCALAPPDATA%\MENGAYING
fn data_dir() -> PathBuf {
    let f = PathBuf::from("F:\\MENGAYINGData");
    if f.exists() {
        return f;
    }
    // F 盘存在且可创建 → 用 F 盘
    if PathBuf::from("F:\\").exists() {
        if fs::create_dir_all(&f).is_ok() {
            return f;
        }
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let d = local.join("MENGAYING");
    let _ = fs::create_dir_all(&d);
    d
}

#[tauri::command]
fn get_data_dir() -> String {
    data_dir().to_string_lossy().into_owned()
}

#[tauri::command]
fn settings_get() -> Result<String, String> {
    let p = data_dir().join("settings.json");
    if p.exists() {
        fs::read_to_string(&p).map_err(|e| format!("读取设置失败: {e}"))
    } else {
        Ok(String::from("{}"))
    }
}

#[tauri::command]
fn settings_set(json: String) -> Result<(), String> {
    fs::create_dir_all(data_dir()).map_err(|e| format!("创建数据目录失败: {e}"))?;
    fs::write(data_dir().join("settings.json"), json).map_err(|e| format!("保存设置失败: {e}"))
}

// ================= 入口 =================

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![
            read_file_bytes,
            write_file_bytes,
            write_file_raw,
            file_exists,
            delete_file,
            append_file,
            get_data_dir,
            api_request,
            settings_get,
            settings_set
        ])
        .run(tauri::generate_context!())
        .expect("MENGAYING 启动失败");
}
