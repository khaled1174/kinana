#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use tauri::Manager;
mod bridge;
#[cfg(feature = "parity-picker")]
mod parity_picker;
#[cfg(feature = "parity-picker")]
use parity_picker::init as dialog_plugin;
#[cfg(not(feature = "parity-picker"))]
use tauri_plugin_dialog::init as dialog_plugin;
fn main() {
    let home = bridge::home().expect("HOME unavailable");
    let app = tauri::Builder::default()
        .manage(bridge::Desktop::new(&home))
        .plugin(dialog_plugin())
        .setup(|app| {
            tauri::WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
                .on_navigation(|url| {
                    (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
                        || (matches!(url.scheme(), "http" | "https")
                            && url.host_str() == Some("tauri.localhost"))
                })
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bridge::bootstrap,
            bridge::answer_audit_rules_prompt,
            bridge::desktop_settings,
            bridge::vault_location_warnings,
            bridge::classification_guide,
            bridge::agent_skill_locations,
            bridge::preview_settings,
            bridge::start_settings,
            bridge::settings_status,
            bridge::cancel_settings,
            bridge::desktop_doctor,
            bridge::start_scan,
            bridge::preview_scan_selection,
            bridge::commit_scan,
            bridge::scan_status,
            bridge::cancel_scan,
            bridge::projects,
            bridge::project_spread,
            bridge::network_project,
            bridge::accept_network_project,
            bridge::revoke_network_project,
            bridge::preview_project,
            bridge::start_project,
            bridge::project_status,
            bridge::cancel_project,
            bridge::catalog,
            bridge::connect_vault,
            bridge::skill_detail,
            bridge::pin_skill,
            bridge::skill_health,
            bridge::health_levels,
            bridge::skill_load,
            bridge::set_health_level,
            bridge::preview_health_off,
            bridge::confirm_health_off,
            bridge::health_line_status,
            bridge::preview_health_line,
            bridge::confirm_health_line,
            bridge::preview_health_line_removal,
            bridge::confirm_health_line_removal,
            bridge::category_skill,
            bridge::review_skill,
            bridge::pending_descriptions,
            bridge::preview_accept_descriptions,
            bridge::accept_descriptions,
            bridge::preview_classify,
            bridge::start_classify,
            bridge::classify_status,
            bridge::cancel_classify,
            bridge::undo_vault,
            bridge::undo_auto_approval,
            bridge::pi_models,
            bridge::reveal_skill_folder,
            bridge::vault_bundles,
            bridge::vault_groups,
            bridge::vault_pair_skips,
            bridge::skip_pair,
            bridge::restore_pair,
            bridge::save_bundle,
            bridge::preview_import,
            bridge::prepare_import,
            bridge::import_status,
            bridge::cancel_import,
            bridge::commit_import,
            bridge::start_sources,
            bridge::sources_status,
            bridge::cancel_sources,
            bridge::improvement_estimate,
            bridge::improvement_run,
            bridge::improvement_cancel,
            bridge::improvement_preview,
            bridge::improvement_apply,
            bridge::improvement_discard,
            bridge::improvement_revert_preview,
            bridge::improvement_revert
        ]);
    #[cfg(feature = "e2e")]
    let app = app
        .plugin(tauri_plugin_wdio::init())
        .plugin(tauri_plugin_wdio_webdriver::init());
    app.build(tauri::generate_context!())
        .expect("could not build Kinana")
        .run(|handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                handle.state::<bridge::Desktop>().close_vault();
            }
        });
}
