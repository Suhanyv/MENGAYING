fn main() {
    // 把应用图标嵌入 exe（资源管理器/任务栏显示）
    let _ = embed_resource::compile("app.rc", embed_resource::NONE);
}
