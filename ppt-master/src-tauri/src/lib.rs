//! PPT Master — desktop shell around the open-source PPT Master skill (MIT, Hugo He).

pub mod agent;
pub mod archive;
pub mod cancel;
pub mod claude;
pub mod commands;
pub mod deck;
pub mod download;
pub mod events;
pub mod fill;
#[cfg(test)]
mod fakeapi;
pub mod fsx;
pub mod installer;
pub mod jobs;
pub mod layout;
pub mod manifest;
pub mod platform;
pub mod runner;
pub mod sample;
pub mod secrets;
#[cfg(all(test, unix))]
mod testkit;

use std::time::Duration;

use tauri::{Manager, RunEvent};

/// Time given to a stopped job to end its programs before the app exits.
const EXIT_GRACE: Duration = Duration::from_millis(400);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(jobs::Jobs::default())
        .manage(commands::Keys(std::sync::Arc::new(secrets::Keychain)))
        .manage(commands::PickedFiles::default())
        .invoke_handler(tauri::generate_handler![
            commands::component_status,
            commands::install_component,
            commands::generate_sample,
            commands::cancel_job,
            commands::reveal_path,
            commands::open_project_page,
            commands::key_status,
            commands::save_api_key,
            commands::delete_api_key,
            commands::deck_limits,
            commands::pick_source_files,
            commands::generate_deck,
            commands::template_status,
            commands::pick_template,
            commands::use_default_template,
            commands::remove_template,
            commands::fill_template,
            commands::template_pages,
            commands::pick_picture,
            commands::build_pages,
            commands::polish_pages,
            commands::open_deck,
            commands::open_console_page,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            eprintln!("error while building PPT Master: {e}");
            std::process::exit(1);
        });

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Never leave uv or Python running in the background after the window is closed.
            if handle.state::<jobs::Jobs>().cancel() {
                std::thread::sleep(EXIT_GRACE);
            }
        }
    });
}
