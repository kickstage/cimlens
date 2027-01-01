#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The plain CIMlens has no plugins. A build with some starts `cimlens_app::run` with them.
    #[allow(unused_mut)]
    let mut plugins: Vec<Box<dyn cimlens::plugin::Plugin>> = Vec::new();
    #[cfg(feature = "demo")]
    plugins.push(Box::new(cimlens_plugin_demo::Demo));
    cimlens_app::run(tauri::generate_context!(), plugins);
}
