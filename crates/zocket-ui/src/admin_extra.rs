//! Admin Import and Apps.
//!
//! Import is `adminFlex.html` plus `adminImport*.js`. Apps is
//! `rocketchat-apps/client/admin` and `apps/is-enabled`. Text fields stay in
//! `AdminExtra`; paint does not write them.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{json, Value};
use slint::ComponentHandle;
use zocket_protocol::Session;
use zocket_protocol::{
    api_url, app_row, apply_saved, as_latest_list, changed_app_settings, compiler_note, curl_line,
    download_import_body, enabled_status, fetch_public_json, file_size_note, format_error,
    highest_version, history_count, history_has_counters, history_has_errors, history_status_key,
    import_progress_params, import_toast_key, importer, importers, install_api_path, install_body,
    installed_id, log_args, manage_app, marketplace_categories_url, marketplace_download_url,
    marketplace_list_url, marketplace_versions_url, message_error_bits, methods_label,
    morph_settings, name_matches, prepare_route, progress_counts, progress_for_key,
    progress_label_key, progress_route, read_file_data, restart_import_params,
    selection_data_params, selection_input, set_setting_bool, set_setting_choice, set_setting_text,
    setup_importer_params, shown_user, sort_apps, start_import_params, status_body,
    support_is_email, tag_installed, uncheck_ids, upload_import_body, user_label, wrap_installed,
    zip_file, FileData, PrepareRoute, ProgressRoute, PAGE_ERROR,
};

use crate::i18n::{self, t, tf};
use crate::i18n_catalog::LANGUAGE_NAMES;
use crate::{
    background, model, notice, session, view, App, AppField, ExtraChoice, ExtraRow, Shared,
};

pub fn paint(ui: &App, st: &crate::State) {
    let page = st.admin.page.as_str();
    let extra = matches!(
        page,
        "import"
            | "import-history"
            | "import-prepare"
            | "import-progress"
            | "apps"
            | "app-install"
            | "app"
            | "app-logs"
    );
    let g = ui.global::<crate::AdminExtra>();
    if !extra {
        if !g.get_fields_stamp().is_empty() {
            g.set_fields_stamp(String::new().into());
            g.set_fields(model(Vec::new()));
        }
        return;
    }
    let lang = st.lang.as_str();
    g.set_mode(page.into());
    g.set_busy(st.admin.busy);
    g.set_note(note_for(st, lang).into());
    g.set_file_name(file_name_for(st).into());
    g.set_show_search(page == "apps" && st.admin.apps_enabled == Some(true));
    g.set_show_url(show_url(st));
    g.set_url_label(url_label(st, lang).into());
    g.set_primary_label(primary_label(st, lang).into());
    g.set_primary_on(!st.admin.busy && !st.admin.app_installing);
    g.set_loading(loading(st));
    g.set_rows(model(rows_for(st, lang)));
    g.set_dirty(
        st.admin
            .app_settings
            .iter()
            .any(|item| flag(item, "hasChanged")),
    );
    let stamp = fields_stamp(&st.admin.app_settings);
    if page == "app" {
        if g.get_fields_stamp().as_str() != stamp {
            g.set_fields(model(fields_for(st, lang)));
            g.set_fields_stamp(stamp.into());
        }
    } else if !g.get_fields_stamp().is_empty() {
        g.set_fields_stamp(String::new().into());
        g.set_fields(model(Vec::new()));
    }
}

pub fn opened(state: &Shared) {
    let page = state.borrow().admin.page.clone();
    match page.as_str() {
        "import-history" => load_history(state),
        "import-prepare" => load_prepare(state),
        "import-progress" => load_progress(state),
        "apps" => load_gate(state),
        "app" => load_manage(state),
        "app-logs" => load_logs(state),
        _ => {}
    }
}

pub fn command(ui: &App, state: &Shared, command: String) {
    let (page, lang) = {
        let st = state.borrow();
        (st.admin.page.clone(), st.lang.clone())
    };
    if let Some(text) = command.strip_prefix("search\n") {
        state.borrow_mut().admin.apps_query = text.to_string();
        view::admin(ui, state);
        return;
    }
    if let Some(url) = command.strip_prefix("submit\n") {
        submit(ui, state, url);
        return;
    }
    if command == "pick" {
        pick_file(ui, state);
        return;
    }
    if let Some(id) = command.strip_prefix("row\n") {
        row_command(ui, state, id);
        return;
    }
    if let Some(id) = command.strip_prefix("check\n") {
        toggle_check(ui, state, id);
        return;
    }
    if let Some(id) = command.strip_prefix("open\n") {
        open_app(ui, state, id);
        return;
    }
    if let Some(id) = command.strip_prefix("get\n") {
        install_listed(ui, state, id);
        return;
    }
    if let Some(url) = command.strip_prefix("link\n") {
        let _ = opener::open(url);
        return;
    }
    if let Some(id) = command.strip_prefix("log\n") {
        let mut st = state.borrow_mut();
        if !st.admin.app_logs_open.remove(id) {
            st.admin.app_logs_open.insert(id.to_string());
        }
        drop(st);
        view::admin(ui, state);
        return;
    }
    match command.as_str() {
        "enable" => enable_apps(ui, state),
        "activate" => set_status(ui, state, true),
        "deactivate" => set_status(ui, state, false),
        "delete" => uninstall(ui, state),
        "save" => save_settings(ui, state),
        "cancel-edit" => reload_settings(state),
        "begin" => begin_import(ui, state),
        "restart" => restart_import(ui, state),
        "uncheck-users" => uncheck(ui, state, true),
        "uncheck-channels" => uncheck(ui, state, false),
        _ => {
            let _ = (page, lang);
        }
    }
}

pub fn edited(ui: &App, state: &Shared, id: String, value: String) {
    let mut st = state.borrow_mut();
    let Some(setting) = st
        .admin
        .app_settings
        .iter_mut()
        .find(|item| text(item, "id") == id)
    else {
        return;
    };
    match text(setting, "type").as_str() {
        "boolean" => set_setting_bool(setting, value == "1"),
        "select" | "language" => set_setting_choice(setting, &value),
        _ => set_setting_text(setting, &value),
    }
    let dirty = st
        .admin
        .app_settings
        .iter()
        .any(|item| flag(item, "hasChanged"));
    drop(st);
    ui.global::<crate::AdminExtra>().set_dirty(dirty);
}

pub fn on_progress(ui: &App, state: &Shared, progress: &Value) {
    let key = state.borrow().admin.import_key.clone();
    if state.borrow().admin.page != "import-progress" || !progress_for_key(progress, &key) {
        return;
    }
    apply_progress(ui, state, progress);
}

pub fn on_app_stream(ui: &App, state: &Shared, event: &str, payload: &Value) {
    let id = payload
        .as_str()
        .map(str::to_string)
        .or_else(|| {
            payload
                .get("appId")
                .and_then(|value| value.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    match event {
        "app/statusUpdate" => {
            let status = payload
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let mut st = state.borrow_mut();
            if st.admin.page == "app" && st.admin.app_id == id {
                if let Some(obj) = st.admin.app.as_object_mut() {
                    obj.insert("status".into(), json!(status));
                }
            }
            drop(st);
            view::admin(ui, state);
        }
        "app/settingUpdated" => {
            if state.borrow().admin.page == "app" && state.borrow().admin.app_id == id {
                reload_settings(state);
            }
        }
        "app/added" | "app/removed" | "app/updated"
            if state.borrow().admin.page == "apps" =>
        {
            load_lists(state);
        }
        _ => {}
    }
}

fn row_command(ui: &App, state: &Shared, id: &str) {
    match id {
        "history" => {
            state.borrow_mut().admin.page = "import-history".into();
            state.borrow_mut().admin.import_history.clear();
            view::admin(ui, state);
            load_history(state);
        }
        "back" => {
            let page = state.borrow().admin.page.clone();
            let next = if page == "app-logs" || page == "app" || page == "app-install" {
                "apps"
            } else {
                "import"
            };
            state.borrow_mut().admin.page = next.into();
            view::admin(ui, state);
            if next == "apps" {
                load_lists(state);
            }
        }
        "uncheck-users" => uncheck(ui, state, true),
        "uncheck-channels" => uncheck(ui, state, false),
        "restart" => restart_import(ui, state),
        "begin" => begin_import(ui, state),
        "enable" => enable_apps(ui, state),
        "activate" => set_status(ui, state, true),
        "deactivate" => set_status(ui, state, false),
        "delete" => uninstall(ui, state),
        "logs" => {
            state.borrow_mut().admin.page = "app-logs".into();
            state.borrow_mut().admin.app_logs.clear();
            state.borrow_mut().admin.app_logs_open.clear();
            view::admin(ui, state);
            load_logs(state);
        }
        "install-page" => {
            state.borrow_mut().admin.page = "app-install".into();
            state.borrow_mut().admin.app_update_id.clear();
            state.borrow_mut().admin.app_file_name.clear();
            state.borrow_mut().admin.app_file = None;
            state.borrow_mut().admin.app_note.clear();
            view::admin(ui, state);
        }
        "sort-name" => sort_by(ui, state, "name"),
        "sort-category" => sort_by(ui, state, "category"),
        "tab-market" => {
            state.borrow_mut().admin.apps_tab = "marketplace".into();
            view::admin(ui, state);
            load_lists(state);
        }
        "tab-installed" => {
            state.borrow_mut().admin.apps_tab = "installed".into();
            view::admin(ui, state);
        }
        "manage-install" => install_manage(ui, state),
        other => {
            if let Some(key) = other.strip_prefix("start-") {
                start_importer(ui, state, key);
            }
        }
    }
}

fn sort_by(ui: &App, state: &Shared, column: &str) {
    let mut st = state.borrow_mut();
    if st.admin.apps_sort == column {
        st.admin.apps_desc = !st.admin.apps_desc;
    } else {
        st.admin.apps_sort = column.into();
        st.admin.apps_desc = false;
    }
    drop(st);
    view::admin(ui, state);
}

fn toggle_check(ui: &App, state: &Shared, id: &str) {
    let mut st = state.borrow_mut();
    if !st.admin.import_checked.remove(id) {
        st.admin.import_checked.insert(id.to_string());
    }
    drop(st);
    view::admin(ui, state);
}

fn uncheck(ui: &App, state: &Shared, users: bool) {
    let mut st = state.borrow_mut();
    let ids = if users {
        uncheck_ids(&st.admin.import_users, "user_id", "is_deleted")
    } else {
        uncheck_ids(&st.admin.import_channels, "channel_id", "is_archived")
    };
    for id in ids {
        st.admin.import_checked.remove(&id);
    }
    drop(st);
    view::admin(ui, state);
}

fn pick_file(ui: &App, state: &Shared) {
    let page = state.borrow().admin.page.clone();
    let dialog = if page == "app-install" {
        rfd::FileDialog::new().add_filter("zip", &["zip"])
    } else {
        rfd::FileDialog::new()
    };
    let Some(path) = dialog.pick_file() else {
        return;
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("import")
        .to_string();
    let bytes = std::fs::read(&path).unwrap_or_default();
    if page == "app-install" {
        if !zip_file(&name, "") {
            return;
        }
        let mut st = state.borrow_mut();
        st.admin.app_file_name = name;
        st.admin.app_file = Some(bytes);
        drop(st);
        view::admin(ui, state);
        return;
    }
    let key = state.borrow().admin.import_key.clone();
    let mime = file_mime(&name);
    state.borrow_mut().admin.import_file_name = name.clone();
    state.borrow_mut().admin.import_preparing = true;
    view::admin(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_import(state);
    background(
        move || {
            let body = upload_import_body(&bytes, mime, &name, &key);
            session
                .post_api("/api/v1/uploadImportFile", body)
                .map_err(|err| err.to_string())?;
            poll_file(&session, &key).map(|data| (gen, data))
        },
        finish_file,
    );
}

fn submit(ui: &App, state: &Shared, url: &str) {
    let page = state.borrow().admin.page.clone();
    if page == "import-prepare" {
        let key = state.borrow().admin.import_key.clone();
        state.borrow_mut().admin.import_preparing = true;
        view::admin(ui, state);
        let Some(session) = session(state) else {
            return;
        };
        let gen = bump_import(state);
        let url = url.to_string();
        background(
            move || {
                session
                    .post_api(
                        "/api/v1/downloadPublicImportFile",
                        download_import_body(&url, &key),
                    )
                    .map_err(|err| err.to_string())?;
                poll_file(&session, &key).map(|data| (gen, data))
            },
            finish_file,
        );
        return;
    }
    if page != "app-install" {
        return;
    }
    let url = url.trim().to_string();
    let (update_id, file) = {
        let st = state.borrow();
        (st.admin.app_update_id.clone(), st.admin.app_file.clone())
    };
    if url.is_empty() {
        let Some(bytes) = file else {
            return;
        };
        let name = state.borrow().admin.app_file_name.clone();
        if !zip_file(&name, "") {
            return;
        }
        state.borrow_mut().admin.app_installing = true;
        view::admin(ui, state);
        let Some(session) = session(state) else {
            return;
        };
        let gen = bump_apps(state);
        background(
            move || {
                let path = install_api_path(&update_id);
                let result = session
                    .post_file(&path, "app", &name, "application/zip", bytes)
                    .map_err(|err| err.to_string());
                (gen, result)
            },
            finish_install,
        );
        return;
    }
    state.borrow_mut().admin.app_installing = true;
    view::admin(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_apps(state);
    background(
        move || {
            let path = install_api_path(&update_id);
            let result = session
                .post_api(&path, install_body(&url))
                .map_err(|err| err.to_string());
            (gen, result)
        },
        finish_install,
    );
}

fn start_importer(ui: &App, state: &Shared, key: &str) {
    if importer(key).is_none() {
        return;
    }
    state.borrow_mut().admin.import_key = key.to_string();
    state.borrow_mut().admin.page = "import-prepare".into();
    state.borrow_mut().admin.import_loaded = false;
    state.borrow_mut().admin.import_preparing = true;
    state.borrow_mut().admin.import_users.clear();
    state.borrow_mut().admin.import_channels.clear();
    state.borrow_mut().admin.import_checked.clear();
    view::admin(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_import(state);
    let key = key.to_string();
    background(
        move || {
            session
                .call("setupImporter", setup_importer_params(&key))
                .map(|value| (gen, value))
                .map_err(|err| err.to_string())
        },
        finish_setup,
    );
}

fn load_prepare(state: &Shared) {
    let key = state.borrow().admin.import_key.clone();
    if importer(&key).is_none() {
        state.borrow_mut().admin.page = "import".into();
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_import(state);
    background(
        move || {
            session
                .call("getImportProgress", import_progress_params(&key))
                .map(|value| (gen, key, value))
                .map_err(|err| err.to_string())
        },
        finish_prepare_progress,
    );
}

fn finish_setup(ui: &App, state: &Shared, result: Result<(u64, Value), String>) {
    match result {
        Ok((gen, progress)) => {
            if state.borrow().admin.import_gen != gen {
                return;
            }
            route_prepare(ui, state, &progress);
        }
        Err(err) => {
            toast_import(ui, state, &err, "importer_setup_error");
            state.borrow_mut().admin.import_preparing = false;
            view::admin(ui, state);
        }
    }
}

fn finish_prepare_progress(ui: &App, state: &Shared, result: Result<(u64, String, Value), String>) {
    match result {
        Ok((gen, _key, progress)) => {
            if state.borrow().admin.import_gen != gen {
                return;
            }
            if progress.is_null() {
                let key = state.borrow().admin.import_key.clone();
                let Some(session) = session(state) else {
                    return;
                };
                let gen = bump_import(state);
                background(
                    move || {
                        session
                            .call("setupImporter", setup_importer_params(&key))
                            .map(|value| (gen, value))
                            .map_err(|err| err.to_string())
                    },
                    finish_setup,
                );
                return;
            }
            route_prepare(ui, state, &progress);
        }
        Err(err) => {
            toast_import(ui, state, &err, "Failed_To_Load_Import_Data");
            state.borrow_mut().admin.import_preparing = false;
            view::admin(ui, state);
        }
    }
}

fn route_prepare(ui: &App, state: &Shared, progress: &Value) {
    match prepare_route(Some(progress)) {
        PrepareRoute::File | PrepareRoute::Invalid | PrepareRoute::Setup => {
            state.borrow_mut().admin.import_preparing = false;
            state.borrow_mut().admin.import_loaded = false;
            view::admin(ui, state);
        }
        PrepareRoute::Progress => {
            state.borrow_mut().admin.page = "import-progress".into();
            view::admin(ui, state);
            load_progress(state);
        }
        PrepareRoute::Selection => load_selection(state),
        PrepareRoute::Restart => {
            let key = state.borrow().admin.import_key.clone();
            let Some(session) = session(state) else {
                return;
            };
            let gen = bump_import(state);
            background(
                move || {
                    session
                        .call("restartImport", restart_import_params(&key))
                        .map(|value| (gen, value))
                        .map_err(|err| err.to_string())
                },
                finish_setup,
            );
        }
    }
}

fn load_selection(state: &Shared) {
    let key = state.borrow().admin.import_key.clone();
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_import(state);
    background(
        move || {
            session
                .call("getSelectionData", selection_data_params(&key))
                .map(|value| (gen, value))
                .map_err(|err| err.to_string())
        },
        finish_selection,
    );
}

fn finish_selection(ui: &App, state: &Shared, result: Result<(u64, Value), String>) {
    match result {
        Ok((gen, data)) => {
            if state.borrow().admin.import_gen != gen {
                return;
            }
            apply_selection(state, &data);
            view::admin(ui, state);
        }
        Err(err) => {
            toast_import(ui, state, &err, "Failed_To_Load_Import_Data");
            state.borrow_mut().admin.import_preparing = false;
            view::admin(ui, state);
        }
    }
}

fn apply_selection(state: &Shared, data: &Value) {
    let users = data
        .get("users")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let channels = data
        .get("channels")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let mut checked = HashSet::new();
    for user in &users {
        if shown_user(user) {
            let id = text(user, "user_id");
            if !id.is_empty() {
                checked.insert(id);
            }
        }
    }
    for channel in &channels {
        let id = text(channel, "channel_id");
        if !id.is_empty() {
            checked.insert(id);
        }
    }
    let messages = data
        .get("message_count")
        .and_then(|value| value.as_i64())
        .unwrap_or(0);
    let mut st = state.borrow_mut();
    st.admin.import_users = users;
    st.admin.import_channels = channels;
    st.admin.import_messages = messages;
    st.admin.import_checked = checked;
    st.admin.import_loaded = true;
    st.admin.import_preparing = false;
}

fn finish_file(ui: &App, state: &Shared, result: Result<(u64, FileData), String>) {
    match result {
        Ok((gen, data)) => {
            if state.borrow().admin.import_gen != gen {
                return;
            }
            match data {
                FileData::Waiting => {
                    state.borrow_mut().admin.import_preparing = true;
                }
                FileData::Invalid => {
                    let lang = state.borrow().lang.clone();
                    let key = state.borrow().admin.import_key.clone();
                    notice(ui, tf(&lang, "Invalid_Export_File", &[("from", &key)]));
                    state.borrow_mut().admin.import_preparing = false;
                    state.borrow_mut().admin.import_loaded = false;
                }
                FileData::Ready {
                    users,
                    channels,
                    message_count,
                } => {
                    apply_selection(
                        state,
                        &json!({"users": users, "channels": channels, "message_count": message_count}),
                    );
                }
            }
            view::admin(ui, state);
        }
        Err(err) => {
            toast_import(ui, state, &err, "Failed_To_upload_Import_File");
            state.borrow_mut().admin.import_preparing = false;
            view::admin(ui, state);
        }
    }
}

fn poll_file(session: &zocket_protocol::Rc0743Session, key: &str) -> Result<FileData, String> {
    let path = format!("/api/v1/getImportFileData?importerKey={key}");
    for _ in 0..120 {
        let body = session.get_api(&path).map_err(|err| err.to_string())?;
        match read_file_data(&body) {
            FileData::Waiting => std::thread::sleep(Duration::from_secs(1)),
            other => return Ok(other),
        }
    }
    Err("Failed_To_Load_Import_Data".into())
}

fn begin_import(ui: &App, state: &Shared) {
    let (key, users, channels, checked) = {
        let st = state.borrow();
        (
            st.admin.import_key.clone(),
            st.admin.import_users.clone(),
            st.admin.import_channels.clone(),
            st.admin.import_checked.clone(),
        )
    };
    let input = selection_input(&users, &channels, &checked);
    state.borrow_mut().admin.busy = true;
    view::admin(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call("startImport", start_import_params(&key, &input))
                .map(|_| key)
                .map_err(|err| err.to_string())
        },
        finish_begin,
    );
}

fn finish_begin(ui: &App, state: &Shared, result: Result<String, String>) {
    state.borrow_mut().admin.busy = false;
    match result {
        Ok(key) => {
            state.borrow_mut().admin.import_key = key;
            state.borrow_mut().admin.page = "import-progress".into();
            view::admin(ui, state);
            load_progress(state);
        }
        Err(err) => {
            toast_import(ui, state, &err, "Failed_To_Load_Import_Data");
            view::admin(ui, state);
        }
    }
}

fn restart_import(ui: &App, state: &Shared) {
    let key = state.borrow().admin.import_key.clone();
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.busy = true;
    view::admin(ui, state);
    background(
        move || {
            session
                .call("restartImport", restart_import_params(&key))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().admin.busy = false;
            match result {
                Ok(_) => {
                    let mut st = state.borrow_mut();
                    st.admin.import_users.clear();
                    st.admin.import_channels.clear();
                    st.admin.import_checked.clear();
                    st.admin.import_loaded = false;
                    st.admin.import_preparing = false;
                    drop(st);
                    view::admin(ui, state);
                }
                Err(err) => {
                    toast_import(ui, state, &err, "Failed_To_Load_Import_Data");
                    view::admin(ui, state);
                }
            }
        },
    );
}

fn load_history(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_import(state);
    background(
        move || {
            session
                .get_api("/api/v1/getLatestImportOperations")
                .map(|value| (gen, value))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok((gen, body)) => {
                if state.borrow().admin.import_gen != gen {
                    return;
                }
                let rows = body.as_array().cloned().unwrap_or_default();
                state.borrow_mut().admin.import_history = rows;
                state.borrow_mut().admin.import_preparing = false;
                view::admin(ui, state);
            }
            Err(err) => {
                toast_import(ui, state, &err, "Failed_To_Load_Import_Data");
                state.borrow_mut().admin.import_preparing = false;
                view::admin(ui, state);
            }
        },
    );
}

fn load_progress(state: &Shared) {
    let key = state.borrow().admin.import_key.to_ascii_lowercase();
    if importer(&key).is_none() {
        state.borrow_mut().admin.page = "import".into();
        return;
    }
    state.borrow_mut().admin.import_key = key.clone();
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_import(state);
    background(
        move || {
            session
                .call("getImportProgress", import_progress_params(&key))
                .map(|value| (gen, value))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok((gen, progress)) => {
                if state.borrow().admin.import_gen != gen {
                    return;
                }
                apply_progress(ui, state, &progress);
            }
            Err(err) => {
                toast_import(ui, state, &err, "Failed_To_Load_Import_Data");
                state.borrow_mut().admin.page = "import".into();
                view::admin(ui, state);
            }
        },
    );
}

fn apply_progress(ui: &App, state: &Shared, progress: &Value) {
    let key = state.borrow().admin.import_key.clone();
    let lang = state.borrow().lang.clone();
    match progress_route(
        importer(&key).is_some(),
        Some(progress).filter(|value| !value.is_null()),
    ) {
        ProgressRoute::List => {
            state.borrow_mut().admin.page = "import".into();
        }
        ProgressRoute::Missing => {
            notice(ui, t(&lang, "Importer_not_in_progress"));
            state.borrow_mut().admin.page = "import-prepare".into();
            state.borrow_mut().admin.import_preparing = false;
        }
        ProgressRoute::Done => {
            let step = progress
                .get("step")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            notice(ui, t(&lang, &progress_label_key(step)));
            state.borrow_mut().admin.page = "import".into();
        }
        ProgressRoute::Failed => {
            let step = progress
                .get("step")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            notice(ui, t(&lang, &progress_label_key(step)));
            state.borrow_mut().admin.page = "import-prepare".into();
            state.borrow_mut().admin.import_preparing = false;
            state.borrow_mut().admin.import_loaded = false;
        }
        ProgressRoute::Stay => {
            let (done, total) = progress_counts(progress);
            let step = progress
                .get("step")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let mut st = state.borrow_mut();
            st.admin.import_step = step;
            st.admin.import_completed = done;
            st.admin.import_total = total;
            st.admin.import_preparing = false;
        }
    }
    view::admin(ui, state);
}

fn load_gate(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_apps(state);
    background(
        move || {
            session
                .call("apps/is-enabled", json!([]))
                .map(|value| (gen, value))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok((gen, value)) => {
                if state.borrow().admin.apps_gen != gen {
                    return;
                }
                let enabled = value.as_bool().unwrap_or(false);
                state.borrow_mut().admin.apps_enabled = Some(enabled);
                state.borrow_mut().admin.apps_error.clear();
                view::admin(ui, state);
                if enabled {
                    load_lists(state);
                }
            }
            Err(_) => {
                state.borrow_mut().admin.apps_enabled = Some(false);
                state.borrow_mut().admin.apps_error = PAGE_ERROR.into();
                view::admin(ui, state);
            }
        },
    );
}

fn enable_apps(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.apps_loading = true;
    state.borrow_mut().admin.apps_error.clear();
    view::admin(ui, state);
    let gen = bump_apps(state);
    background(
        move || {
            session
                .call("apps/go-enable", json!([]))
                .map(|_| gen)
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().admin.apps_loading = false;
            match result {
                Ok(gen) => {
                    if state.borrow().admin.apps_gen != gen {
                        return;
                    }
                    state.borrow_mut().admin.apps_enabled = Some(true);
                    state.borrow_mut().admin.page = "apps".into();
                    view::admin(ui, state);
                    load_lists(state);
                }
                Err(_) => {
                    state.borrow_mut().admin.apps_error = PAGE_ERROR.into();
                    view::admin(ui, state);
                }
            }
        },
    );
}

fn load_lists(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.apps_loading = true;
    let gen = bump_apps(state);
    background(
        move || {
            let installed = session
                .get_api("/api/apps")
                .map_err(|err| err.to_string())?;
            let market = fetch_public_json(&marketplace_list_url()).unwrap_or(Value::Null);
            let _ = fetch_public_json(&marketplace_categories_url());
            Ok::<_, String>((gen, installed, market))
        },
        |ui, state, result: Result<(u64, Value, Value), String>| match result {
            Ok((gen, installed, market)) => {
                if state.borrow().admin.apps_gen != gen {
                    return;
                }
                let apps = installed
                    .get("apps")
                    .and_then(|value| value.as_array())
                    .cloned()
                    .unwrap_or_default();
                let mut market = as_latest_list(&market);
                let wrapped = wrap_installed(&apps);
                tag_installed(&mut market, &wrapped);
                let mut st = state.borrow_mut();
                st.admin.apps_installed = wrapped;
                st.admin.apps_market = market;
                st.admin.apps_ready = true;
                st.admin.apps_loading = false;
                drop(st);
                view::admin(ui, state);
            }
            Err(err) => {
                notice(ui, err);
                state.borrow_mut().admin.apps_loading = false;
                state.borrow_mut().admin.apps_ready = true;
                view::admin(ui, state);
            }
        },
    );
}

fn open_app(ui: &App, state: &Shared, id: &str) {
    state.borrow_mut().admin.app_id = id.to_string();
    state.borrow_mut().admin.page = "app".into();
    state.borrow_mut().admin.app = Value::Null;
    state.borrow_mut().admin.app_settings.clear();
    state.borrow_mut().admin.app_apis.clear();
    state.borrow_mut().admin.app_ready = false;
    state.borrow_mut().admin.app_error.clear();
    view::admin(ui, state);
    load_manage(state);
}

fn load_manage(state: &Shared) {
    let id = state.borrow().admin.app_id.clone();
    if id.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let server = state.borrow().server.clone();
    let gen = bump_apps(state);
    background(
        move || {
            let installed = session
                .get_api("/api/apps")
                .map_err(|err| err.to_string())?;
            let local = installed
                .get("apps")
                .and_then(|value| value.as_array())
                .and_then(|apps| apps.iter().find(|app| text(app, "id") == id))
                .cloned();
            let remote = fetch_public_json(&marketplace_versions_url(&id))
                .ok()
                .and_then(|value| highest_version(&value));
            let settings = session
                .get_api(&format!("/api/apps/{id}/settings"))
                .unwrap_or(json!({}));
            let apis = session
                .get_api(&format!("/api/apps/{id}/apis"))
                .unwrap_or(json!({}));
            Ok::<_, String>((
                gen,
                server,
                manage_app(local.as_ref(), remote.as_ref()),
                settings,
                apis,
            ))
        },
        |ui, state, result: Result<(u64, String, Value, Value, Value), String>| match result {
            Ok((gen, _server, app, settings, apis)) => {
                if state.borrow().admin.apps_gen != gen {
                    return;
                }
                let mut st = state.borrow_mut();
                st.admin.app = app;
                st.admin.app_settings = morph_settings(&settings);
                st.admin.app_apis = apis
                    .get("apis")
                    .and_then(|value| value.as_array())
                    .cloned()
                    .unwrap_or_default();
                st.admin.app_ready = true;
                st.admin.app_error.clear();
                drop(st);
                view::admin(ui, state);
            }
            Err(err) => {
                state.borrow_mut().admin.app_error = err;
                state.borrow_mut().admin.app_ready = true;
                view::admin(ui, state);
            }
        },
    );
}

fn install_listed(ui: &App, state: &Shared, id: &str) {
    let version = {
        let st = state.borrow();
        st.admin
            .apps_market
            .iter()
            .chain(st.admin.apps_installed.iter())
            .find(|app| app.pointer("/latest/id").and_then(|value| value.as_str()) == Some(id))
            .and_then(|app| {
                app.pointer("/latest/version")
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_default()
    };
    let url = marketplace_download_url(id, &version);
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.busy = true;
    view::admin(ui, state);
    background(
        move || {
            session
                .post_api("/api/apps/", install_body(&url))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().admin.busy = false;
            match result {
                Ok(body) => {
                    if installed_id(&body).is_none() {
                        let note = compiler_note(&body);
                        if !note.is_empty() {
                            notice(ui, note);
                        }
                    }
                    view::admin(ui, state);
                    load_lists(state);
                }
                Err(err) => {
                    notice(ui, err);
                    view::admin(ui, state);
                }
            }
        },
    );
}

fn install_manage(ui: &App, state: &Shared) {
    let (id, version, update) = {
        let st = state.borrow();
        (
            st.admin.app_id.clone(),
            text(&st.admin.app, "version"),
            st.admin.app.get("newVersion").is_some(),
        )
    };
    let url = marketplace_download_url(&id, &version);
    let path = if update {
        install_api_path(&id)
    } else {
        install_api_path("")
    };
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.busy = true;
    view::admin(ui, state);
    background(
        move || {
            session
                .post_api(&path, install_body(&url))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().admin.busy = false;
            match result {
                Ok(body) => {
                    if let Some(note) = installed_id(&body).is_none().then(|| compiler_note(&body))
                    {
                        if !note.is_empty() {
                            state.borrow_mut().admin.app_error = note;
                        }
                    }
                    view::admin(ui, state);
                    load_manage(state);
                }
                Err(err) => {
                    state.borrow_mut().admin.app_error = err;
                    view::admin(ui, state);
                }
            }
        },
    );
}

fn set_status(ui: &App, state: &Shared, activate: bool) {
    let id = state.borrow().admin.app_id.clone();
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.busy = true;
    view::admin(ui, state);
    background(
        move || {
            session
                .post_api(&format!("/api/apps/{id}/status"), status_body(activate))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().admin.busy = false;
            match result {
                Ok(body) => {
                    let status = body.get("status").cloned().unwrap_or(Value::Null);
                    if let Some(obj) = state.borrow_mut().admin.app.as_object_mut() {
                        obj.insert("status".into(), status);
                    }
                    view::admin(ui, state);
                }
                Err(err) => {
                    notice(ui, err);
                    view::admin(ui, state);
                }
            }
        },
    );
}

fn uninstall(ui: &App, state: &Shared) {
    let id = state.borrow().admin.app_id.clone();
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.app_ready = false;
    view::admin(ui, state);
    background(
        move || {
            session
                .delete_json(&format!("/api/apps/{id}"))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(_) => {
                state.borrow_mut().admin.page = "apps".into();
                view::admin(ui, state);
                load_lists(state);
            }
            Err(err) => {
                notice(ui, err);
                state.borrow_mut().admin.app_ready = true;
                view::admin(ui, state);
            }
        },
    );
}

fn save_settings(ui: &App, state: &Shared) {
    let (id, changed) = {
        let st = state.borrow();
        (
            st.admin.app_id.clone(),
            changed_app_settings(&st.admin.app_settings),
        )
    };
    if changed.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().admin.busy = true;
    view::admin(ui, state);
    background(
        move || {
            session
                .post_api(
                    &format!("/api/apps/{id}/settings"),
                    json!({ "settings": changed }),
                )
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().admin.busy = false;
            match result {
                Ok(body) => {
                    let updated = body
                        .get("updated")
                        .and_then(|value| value.as_array())
                        .cloned()
                        .unwrap_or_default();
                    apply_saved(&mut state.borrow_mut().admin.app_settings, &updated);
                    view::admin(ui, state);
                }
                Err(err) => {
                    notice(ui, err);
                    view::admin(ui, state);
                }
            }
        },
    );
}

fn reload_settings(state: &Shared) {
    let id = state.borrow().admin.app_id.clone();
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .get_api(&format!("/api/apps/{id}/settings"))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            if let Ok(body) = result {
                state.borrow_mut().admin.app_settings = morph_settings(&body);
            }
            view::admin(ui, state);
        },
    );
}

fn load_logs(state: &Shared) {
    let id = state.borrow().admin.app_id.clone();
    let Some(session) = session(state) else {
        return;
    };
    let gen = bump_apps(state);
    background(
        move || {
            let app = session.get_api(&format!("/api/apps/{id}")).ok();
            let logs = session
                .get_api(&format!("/api/apps/{id}/logs"))
                .map_err(|err| err.to_string())?;
            Ok::<_, String>((gen, app, logs))
        },
        |ui, state, result: Result<(u64, Option<Value>, Value), String>| match result {
            Ok((gen, app, logs)) => {
                if state.borrow().admin.apps_gen != gen {
                    return;
                }
                let mut st = state.borrow_mut();
                if let Some(app) = app.and_then(|value| value.get("app").cloned()) {
                    st.admin.app = app;
                }
                st.admin.app_logs = logs
                    .get("logs")
                    .and_then(|value| value.as_array())
                    .cloned()
                    .unwrap_or_default();
                st.admin.app_ready = true;
                st.admin.app_error.clear();
                drop(st);
                view::admin(ui, state);
            }
            Err(err) => {
                state.borrow_mut().admin.app_error = err;
                state.borrow_mut().admin.app_ready = true;
                view::admin(ui, state);
            }
        },
    );
}

fn finish_install(ui: &App, state: &Shared, result: (u64, Result<Value, String>)) {
    let (gen, result) = result;
    if state.borrow().admin.apps_gen != gen {
        return;
    }
    state.borrow_mut().admin.app_installing = false;
    match result {
        Ok(body) => match installed_id(&body) {
            Some(id) => {
                state.borrow_mut().admin.app_note.clear();
                open_app(ui, state, &id);
            }
            None => {
                let note = compiler_note(&body);
                state.borrow_mut().admin.app_note = note.clone();
                if !note.is_empty() {
                    notice(ui, note);
                }
                view::admin(ui, state);
            }
        },
        Err(err) => {
            state.borrow_mut().admin.app_note = err.clone();
            notice(ui, err);
            view::admin(ui, state);
        }
    }
}

fn rows_for(st: &crate::State, lang: &str) -> Vec<ExtraRow> {
    match st.admin.page.as_str() {
        "import" => import_rows(lang),
        "import-history" => history_rows(st, lang),
        "import-prepare" => prepare_rows(st, lang),
        "import-progress" => progress_rows(st, lang),
        "apps" => apps_rows(st, lang),
        "app" => manage_rows(st, lang),
        "app-logs" => log_rows(st, lang),
        "app-install" => vec![line(
            "button",
            "back",
            &t(lang, "Cancel"),
            "",
            "",
            false,
            false,
        )],
        _ => Vec::new(),
    }
}

fn import_rows(lang: &str) -> Vec<ExtraRow> {
    let mut rows = vec![
        line(
            "section",
            "history-head",
            &t(lang, "Import History"),
            "",
            "",
            false,
            false,
        ),
        line(
            "prose",
            "history-copy",
            &t(lang, "View the status of all import operations."),
            "",
            "",
            false,
            false,
        ),
        line(
            "button",
            "history",
            &t(lang, "View History"),
            "",
            "",
            false,
            true,
        ),
    ];
    for item in importers() {
        rows.push(line("section", item.key, item.name, "", "", false, false));
        rows.push(line(
            "prose",
            &format!("desc-{}", item.key),
            &tf(lang, "Importer_From_Description", &[("from", item.name)]),
            "",
            "",
            false,
            false,
        ));
        rows.push(line(
            "button",
            &format!("start-{}", item.key),
            &t(lang, "Start"),
            "",
            "",
            false,
            true,
        ));
    }
    rows
}

fn prepare_rows(st: &crate::State, lang: &str) -> Vec<ExtraRow> {
    let Some(item) = importer(&st.admin.import_key) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for (text_key, href) in item.warnings {
        rows.push(line("warn", href, &t(lang, text_key), "", "", false, false));
        rows.push(line("link", href, href, "", "", false, false));
    }
    if !st.admin.import_loaded {
        return rows;
    }
    rows.push(line(
        "section",
        "actions",
        &t(lang, "Actions"),
        "",
        "",
        false,
        false,
    ));
    rows.push(line(
        "button",
        "uncheck-users",
        &t(lang, "Importer_Prepare_Uncheck_Deleted_Users"),
        "",
        "",
        false,
        false,
    ));
    rows.push(line(
        "button",
        "uncheck-channels",
        &t(lang, "Importer_Prepare_Uncheck_Archived_Channels"),
        "",
        "",
        false,
        false,
    ));
    rows.push(line(
        "button",
        "restart",
        &t(lang, "Importer_Prepare_Restart_Import"),
        "",
        "",
        false,
        false,
    ));
    rows.push(line(
        "button",
        "begin",
        &t(lang, "Importer_Prepare_Start_Import"),
        "",
        "",
        false,
        true,
    ));
    if st.admin.import_users.iter().any(shown_user) {
        rows.push(line(
            "section",
            "users",
            &t(lang, "Users"),
            "",
            "",
            false,
            false,
        ));
        for user in &st.admin.import_users {
            if !shown_user(user) {
                continue;
            }
            let id = text(user, "user_id");
            let mut detail = String::new();
            if flag(user, "is_deleted") {
                detail = format!("({})", t(lang, "Deleted"));
            }
            if flag(user, "is_email_taken") {
                detail = format!("({})", t(lang, "Duplicated_Email_address_will_be_ignored"));
            }
            rows.push(line(
                "check",
                &id,
                &user_label(user),
                &detail,
                "",
                st.admin.import_checked.contains(&id),
                false,
            ));
        }
    }
    if !st.admin.import_channels.is_empty() {
        rows.push(line(
            "section",
            "channels",
            &t(lang, "Channels"),
            "",
            "",
            false,
            false,
        ));
        for channel in &st.admin.import_channels {
            let id = text(channel, "channel_id");
            let mut detail = String::new();
            if flag(channel, "is_archived") {
                detail = format!("({})", t(lang, "Importer_Archived"));
            }
            if flag(channel, "is_private") {
                let extra = format!("({})", t(lang, "Private_Group"));
                detail = if detail.is_empty() {
                    extra
                } else {
                    format!("{detail} {extra}")
                };
            }
            rows.push(line(
                "check",
                &id,
                &text(channel, "name"),
                &detail,
                "",
                st.admin.import_checked.contains(&id),
                false,
            ));
        }
    }
    rows.push(line(
        "section",
        "messages",
        &format!("{}: {}", t(lang, "Messages"), st.admin.import_messages),
        "",
        "",
        false,
        false,
    ));
    rows
}

fn progress_rows(st: &crate::State, lang: &str) -> Vec<ExtraRow> {
    let label = if st.admin.import_step.is_empty() {
        t(lang, "Loading...")
    } else {
        t(lang, &progress_label_key(&st.admin.import_step))
    };
    vec![
        line("prose", "step", &label, "", "", false, false),
        line(
            "prose",
            "count",
            &format!("{} / {}", st.admin.import_completed, st.admin.import_total),
            "",
            "",
            false,
            false,
        ),
        line(
            "prose",
            "close",
            &t(lang, "You_can_close_this_window_now"),
            "",
            "",
            false,
            false,
        ),
    ]
}

fn history_rows(st: &crate::State, lang: &str) -> Vec<ExtraRow> {
    let mut rows = vec![line(
        "button",
        "back",
        &t(lang, "Back"),
        "",
        "",
        false,
        true,
    )];
    for (index, record) in st.admin.import_history.iter().enumerate() {
        let status = record
            .get("status")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let key = history_status_key(status);
        let status_text = if key.is_empty() {
            status.to_string()
        } else {
            t(lang, key)
        };
        rows.push(line(
            "section",
            &format!("h{index}"),
            &status_text,
            "",
            "",
            false,
            false,
        ));
        rows.push(line(
            "prose",
            &format!("type{index}"),
            &format!(
                "{}: {} [{}]",
                t(lang, "Import_Type"),
                text(record, "type"),
                text(record, "importerKey")
            ),
            "",
            "",
            false,
            false,
        ));
        let updated = stamp(record.get("_updatedAt"));
        if !updated.is_empty() {
            rows.push(line(
                "prose",
                &format!("up{index}"),
                &format!("{}: {updated}", t(lang, "Last_Updated")),
                "",
                "",
                false,
                false,
            ));
        }
        if history_has_counters(record) {
            rows.push(line(
                "prose",
                &format!("c{index}"),
                &format!(
                    "{}: {} {} / {} {} / {} {} / {} {}",
                    t(lang, "Counters"),
                    t(lang, "Users"),
                    history_count(record, "users"),
                    t(lang, "Channels"),
                    history_count(record, "channels"),
                    t(lang, "Messages"),
                    history_count(record, "messages"),
                    t(lang, "Total"),
                    history_count(record, "total")
                ),
                "",
                "",
                false,
                false,
            ));
        }
        if history_has_errors(record) {
            rows.push(line(
                "section",
                &format!("err{index}"),
                &t(lang, "Errors_and_Warnings"),
                "",
                "",
                false,
                false,
            ));
            if let Some(users) = record
                .pointer("/fileData/users")
                .and_then(|value| value.as_array())
            {
                for user in users {
                    if flag(user, "is_email_taken") {
                        rows.push(line(
                            "warn",
                            &format!("mail{index}-{}", text(user, "email")),
                            &format!(
                                "{}: {}",
                                t(lang, "Email_already_exists"),
                                text(user, "email")
                            ),
                            "",
                            "",
                            false,
                            false,
                        ));
                    }
                    if let Some(error) = user.get("error") {
                        rows.push(line(
                            "warn",
                            &format!("ue{index}-{}", text(user, "email")),
                            &format!("{}: {}", text(user, "email"), format_error(error)),
                            "",
                            "",
                            false,
                            false,
                        ));
                    }
                }
            }
            if let Some(errors) = record.get("errors").and_then(|value| value.as_array()) {
                if !errors.is_empty() {
                    rows.push(line(
                        "section",
                        &format!("msg{index}"),
                        &t(lang, "Not_Imported_Messages_Title"),
                        "",
                        "",
                        false,
                        false,
                    ));
                }
                for error in errors {
                    for (label, value) in message_error_bits(error) {
                        let shown = if label == "Message_Time" {
                            stamp(Some(&Value::String(value)))
                        } else {
                            value
                        };
                        rows.push(line(
                            "prose",
                            &format!("bit{index}-{label}"),
                            &format!("{}: {shown}", t(lang, label)),
                            "",
                            "",
                            false,
                            false,
                        ));
                    }
                }
            }
        }
    }
    rows
}

fn apps_rows(st: &crate::State, lang: &str) -> Vec<ExtraRow> {
    if st.admin.apps_enabled == Some(false) {
        return vec![
            line("section", "what", &t(lang, "Apps_WhatIsIt"), "", "", false, false),
            line("prose", "p1", &t(lang, "Apps_WhatIsIt_paragraph1"), "", "", false, false),
            line("prose", "p2", &t(lang, "Apps_WhatIsIt_paragraph2"), "", "", false, false),
            line("prose", "p3", &t(lang, "Apps_WhatIsIt_paragraph3"), "", "", false, false),
            line(
                "link",
                "https://github.com/RocketChat/Rocket.Chat.Apps-dev-environment/blob/master/README.md",
                "https://github.com/RocketChat/Rocket.Chat.Apps-dev-environment/blob/master/README.md",
                "",
                "",
                false,
                false,
            ),
            line("prose", "p4", &t(lang, "Apps_WhatIsIt_paragraph4"), "", "", false, false),
            line("button", "enable", &t(lang, "Enable"), "", "", false, true),
        ];
    }
    if st.admin.apps_enabled != Some(true) {
        return Vec::new();
    }
    // One horizontal bar each for the tabs and the sort buttons, as in the
    // original; five stacked full rows pushed the app list down a screen.
    // "tabs": title/detail/meta are the Marketplace/Installed/Install
    // labels, `on` marks the Installed tab. "sort": title/detail are the
    // Name/Category labels. The command ids are fixed in the Slint bar.
    let mut rows = vec![
        line(
            "tabs",
            "apps-tabs",
            &t(lang, "Marketplace"),
            &t(lang, "Installed"),
            &t(lang, "Install"),
            st.admin.apps_tab == "installed",
            false,
        ),
        line(
            "sort",
            "apps-sort",
            &t(lang, "Name"),
            &t(lang, "Category"),
            "",
            false,
            false,
        ),
    ];
    let marketplace = st.admin.apps_tab != "installed";
    let mut source = if marketplace {
        st.admin.apps_market.clone()
    } else {
        st.admin.apps_installed.clone()
    };
    source.retain(|app| name_matches(app, &st.admin.apps_query));
    sort_apps(&mut source, &st.admin.apps_sort, st.admin.apps_desc);
    for app in &source {
        let row = app_row(app, marketplace);
        let author = if row.author.is_empty() {
            String::new()
        } else {
            format!("by {}", row.author)
        };
        let summary: String = row
            .summary
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(160)
            .collect();
        let detail = if author.is_empty() {
            summary.clone()
        } else if summary.is_empty() {
            author
        } else {
            format!("{author} — {summary}")
        };
        rows.push(ExtraRow {
            id: row.id.into(),
            kind: "app".into(),
            title: row.name.into(),
            detail: detail.into(),
            meta: String::new().into(), // original list shows summary only
            on: row.installed,
            primary: row.offer_install,
        });
        let _ = row.categories;
    }
    rows
}

fn manage_rows(st: &crate::State, lang: &str) -> Vec<ExtraRow> {
    if !st.admin.app_error.is_empty() {
        return vec![
            line("warn", "err", &st.admin.app_error, "", "", false, false),
            line("button", "back", &t(lang, "Back"), "", "", false, false),
        ];
    }
    if !st.admin.app_ready || st.admin.app.is_null() {
        return Vec::new();
    }
    let app = &st.admin.app;
    let mut rows = vec![line(
        "button",
        "back",
        &t(lang, "Back"),
        "",
        "",
        false,
        false,
    )];
    rows.push(line(
        "section",
        "name",
        &text(app, "name"),
        "",
        "",
        false,
        false,
    ));
    let author = text_path(app, "/author/name");
    if !author.is_empty() {
        rows.push(line(
            "prose",
            "by",
            &format!("by {author} | Version {}", text(app, "version")),
            "",
            "",
            false,
            false,
        ));
    }
    let status = text(app, "status");
    if !status.is_empty() {
        rows.push(line(
            "prose",
            "status",
            &t(lang, &format!("App_status_{status}")),
            "",
            "",
            false,
            false,
        ));
    }
    let installed = flag(app, "installed");
    if installed {
        if app.get("newVersion").is_some() {
            rows.push(line(
                "button",
                "manage-install",
                &tf(
                    lang,
                    "Update_to_version",
                    &[("version", &text(app, "newVersion"))],
                ),
                "",
                "",
                false,
                true,
            ));
        }
        rows.push(line(
            "button",
            "delete",
            &t(lang, "Delete"),
            "",
            "",
            false,
            false,
        ));
        if enabled_status(&status) {
            rows.push(line(
                "button",
                "deactivate",
                &t(lang, "Deactivate"),
                "",
                "",
                false,
                false,
            ));
        } else {
            rows.push(line(
                "button",
                "activate",
                &t(lang, "Activate"),
                "",
                "",
                false,
                false,
            ));
        }
        rows.push(line(
            "button",
            "logs",
            &t(lang, "View_Logs"),
            "",
            "",
            false,
            false,
        ));
    } else {
        rows.push(line(
            "button",
            "manage-install",
            &t(lang, "Install"),
            "",
            "",
            false,
            true,
        ));
    }
    let categories = app.get("categories").and_then(|value| value.as_array());
    if categories.is_some_and(|items| !items.is_empty()) {
        rows.push(line(
            "section",
            "cats",
            &t(lang, "Categories"),
            "",
            "",
            false,
            false,
        ));
        if let Some(items) = categories {
            let label = items
                .iter()
                .filter_map(|value| value.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            rows.push(line("prose", "cat", &label, "", "", false, false));
        }
    }
    rows.push(line(
        "section",
        "contact",
        &t(lang, "Contact"),
        "",
        "",
        false,
        false,
    ));
    let home = text_path(app, "/author/homepage");
    if !home.is_empty() {
        rows.push(line(
            "prose",
            "site-label",
            &t(lang, "Author_Site"),
            "",
            "",
            false,
            false,
        ));
        rows.push(line("link", &home, &home, "", "", false, false));
    }
    let support = text_path(app, "/author/support");
    if !support.is_empty() {
        rows.push(line(
            "prose",
            "support-label",
            &t(lang, "Support"),
            "",
            "",
            false,
            false,
        ));
        let href = if support_is_email(&support) {
            format!("mailto:{support}")
        } else {
            support.clone()
        };
        rows.push(line("link", &href, &support, "", "", false, false));
    }
    rows.push(line(
        "section",
        "details",
        &t(lang, "Details"),
        "",
        "",
        false,
        false,
    ));
    let summary = text(app, "summary");
    if !summary.is_empty() {
        rows.push(line("prose", "summary", &summary, "", "", false, false));
    }
    let description = text(app, "description");
    if !description.is_empty() {
        rows.push(line("prose", "desc", &description, "", "", false, false));
    }
    if !st.admin.app_apis.is_empty() {
        rows.push(line(
            "section",
            "apis",
            &t(lang, "Apis"),
            "",
            "",
            false,
            false,
        ));
        for api in &st.admin.app_apis {
            let methods = methods_label(api.get("methods").unwrap_or(&Value::Null));
            let path = text(api, "path");
            let title = format!("{methods} {path}");
            let mut curls = Vec::new();
            if let Some(examples) = api.get("examples").and_then(|value| value.as_object()) {
                if let Some(list) = api.get("methods").and_then(|value| value.as_array()) {
                    for method in list {
                        let Some(name) = method.as_str() else {
                            continue;
                        };
                        let example = examples.get(name).cloned().unwrap_or(Value::Null);
                        let url = api_url(&st.server, &text(api, "computedPath"));
                        curls.push(curl_line(name, &url, &example));
                    }
                }
            }
            rows.push(line(
                "api",
                &text(api, "path"),
                &title,
                &curls.join("\n\n"),
                "",
                false,
                false,
            ));
        }
    }
    if !st.admin.app_settings.is_empty() {
        rows.push(line(
            "section",
            "settings",
            &t(lang, "Settings"),
            "",
            "",
            false,
            false,
        ));
    }
    rows
}

fn log_rows(st: &crate::State, lang: &str) -> Vec<ExtraRow> {
    let mut rows = Vec::new();
    if !st.admin.app_error.is_empty() {
        rows.push(line(
            "warn",
            "err",
            &st.admin.app_error,
            "",
            "",
            false,
            false,
        ));
    }
    let name = text(&st.admin.app, "name");
    rows.push(line(
        "button",
        "back",
        &t(lang, "Back"),
        "",
        "",
        false,
        false,
    ));
    if !name.is_empty() {
        rows.push(line(
            "section",
            "title",
            &format!("{}: \"{name}\"", t(lang, "View_the_Logs_for")),
            "",
            "",
            false,
            false,
        ));
    }
    for (index, log) in st.admin.app_logs.iter().enumerate() {
        let id = log
            .get("_id")
            .and_then(|value| value.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| index.to_string());
        let when = i18n::receipt_stamp(lang, &zocket_protocol::ts_string(log.get("_createdAt")));
        let method = text(log, "method");
        let total = log
            .get("totalTime")
            .map(|value| value.to_string())
            .unwrap_or_else(|| "0".into());
        let title = format!("{when}: \"{method}\" ({total}ms)");
        let open = st.admin.app_logs_open.contains(&id);
        let detail = if open {
            let mut lines = vec![
                format!("Method: {method}"),
                format!(
                    "Start Time: {}",
                    log.get("startTime")
                        .map(|value| value.to_string())
                        .unwrap_or_default()
                ),
                format!(
                    "End Time: {}",
                    log.get("endTime")
                        .map(|value| value.to_string())
                        .unwrap_or_default()
                ),
                format!("Total Time: {total}ms"),
            ];
            if let Some(entries) = log.get("entries").and_then(|value| value.as_array()) {
                lines.push(format!("Log Entries: {}", entries.len()));
                for entry in entries {
                    lines.push(format!(
                        "Timestamp: {}  Severity: {}  Caller: {}",
                        entry
                            .get("timestamp")
                            .map(|value| value.to_string())
                            .unwrap_or_default(),
                        text(entry, "severity"),
                        text(entry, "caller")
                    ));
                    lines.push(log_args(entry.get("args").unwrap_or(&Value::Null)));
                }
            }
            lines.join("\n")
        } else {
            String::new()
        };
        rows.push(line("log", &id, &title, &detail, "", open, false));
    }
    rows
}

fn fields_for(st: &crate::State, lang: &str) -> Vec<AppField> {
    st.admin
        .app_settings
        .iter()
        .map(|setting| field_of(lang, setting))
        .collect()
}

fn field_of(lang: &str, setting: &Value) -> AppField {
    let kind = match text(setting, "type").as_str() {
        "boolean" => "bool",
        "select" => "select",
        "language" => "language",
        "code" => "code",
        "password" => "password",
        "int" => "int",
        "color" => "color",
        _ => "string",
    };
    let label_key = text(setting, "i18nLabel");
    let label = if label_key.is_empty() {
        text(setting, "id")
    } else {
        t(lang, &label_key)
    };
    let placeholder_key = text(setting, "i18nPlaceholder");
    let placeholder = if placeholder_key.trim().is_empty() {
        String::new()
    } else {
        t(lang, &placeholder_key)
    };
    let description_key = text(setting, "i18nDescription");
    let description = if description_key.is_empty() {
        String::new()
    } else {
        t(lang, &description_key)
    };
    let alert_key = text(setting, "i18nAlert");
    let alert = if alert_key.is_empty() {
        String::new()
    } else {
        t(lang, &alert_key)
    };
    let value = match setting.get("value") {
        Some(Value::Bool(true)) => "1".into(),
        Some(Value::Bool(false)) => "0".into(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    };
    let mut choices = Vec::new();
    let mut current = String::new();
    if kind == "select" {
        if let Some(values) = setting.get("values").and_then(|value| value.as_array()) {
            for choice in values {
                let key = text(choice, "key");
                let label = t(lang, &text(choice, "i18nLabel"));
                if key == value {
                    current = label.clone();
                }
                choices.push(ExtraChoice {
                    key: key.into(),
                    label: label.into(),
                });
            }
        }
    }
    if kind == "language" {
        choices.push(ExtraChoice {
            key: String::new().into(),
            label: "Default".into(),
        });
        if value.is_empty() {
            current = "Default".into();
        }
        for (code, name) in LANGUAGE_NAMES {
            if *code == value {
                current = (*name).into();
            }
            choices.push(ExtraChoice {
                key: (*code).into(),
                label: (*name).into(),
            });
        }
    }
    AppField {
        id: text(setting, "id").into(),
        kind: kind.into(),
        label: label.into(),
        placeholder: placeholder.into(),
        description: description.into(),
        alert: alert.into(),
        value: value.into(),
        current: current.into(),
        multiline: flag(setting, "multiline") || kind == "code",
        secret: kind == "password",
        changed: flag(setting, "hasChanged"),
        choices: model_choices(choices),
    }
}

fn model_choices(choices: Vec<ExtraChoice>) -> slint::ModelRc<ExtraChoice> {
    model(choices)
}

fn note_for(st: &crate::State, lang: &str) -> String {
    if st.admin.page == "import-prepare" && !st.admin.import_loaded && !st.admin.import_preparing {
        let note = file_size_note(st.setting_i64("FileUpload_MaxFileSize", 0));
        if note.unlimited {
            return t(lang, "Importer_Upload_Unlimited_FileSize");
        }
        let size = tf(lang, "FileSize_MB", &[("fileSize", &note.megabytes)]);
        return tf(
            lang,
            "Importer_Upload_FileSize_Message",
            &[("maxFileSize", &size)],
        );
    }
    if st.admin.page == "apps" && !st.admin.apps_error.is_empty() {
        return st.admin.apps_error.clone();
    }
    if st.admin.page == "app-install" {
        return st.admin.app_note.clone();
    }
    String::new()
}

fn show_url(st: &crate::State) -> bool {
    (st.admin.page == "import-prepare" && !st.admin.import_loaded && !st.admin.import_preparing)
        || st.admin.page == "app-install"
}

fn url_label(st: &crate::State, lang: &str) -> String {
    if st.admin.page == "app-install" {
        t(lang, "App_Url_to_Install_From")
    } else {
        t(lang, "Importer_ExternalUrl_Description")
    }
}

fn primary_label(st: &crate::State, lang: &str) -> String {
    if st.admin.page == "app-install" && !st.admin.app_update_id.is_empty() {
        t(lang, "Update")
    } else if st.admin.page == "app-install" {
        t(lang, "Install")
    } else {
        t(lang, "Import")
    }
}

fn file_name_for(st: &crate::State) -> String {
    if st.admin.page == "app-install" {
        st.admin.app_file_name.clone()
    } else {
        st.admin.import_file_name.clone()
    }
}

fn loading(st: &crate::State) -> bool {
    match st.admin.page.as_str() {
        "import-history" | "import-prepare" => st.admin.import_preparing,
        "apps" => st.admin.apps_enabled.is_none() || st.admin.apps_loading,
        "app" | "app-logs" => !st.admin.app_ready && st.admin.app_error.is_empty(),
        "app-install" => st.admin.app_installing,
        _ => false,
    }
}

fn fields_stamp(settings: &[Value]) -> String {
    settings
        .iter()
        .map(|setting| {
            format!(
                "{}:{}:{}",
                text(setting, "id"),
                text(setting, "type"),
                setting
                    .get("oldValue")
                    .map(|value| value.to_string())
                    .unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn line(
    kind: &str,
    id: &str,
    title: &str,
    detail: &str,
    meta: &str,
    on: bool,
    primary: bool,
) -> ExtraRow {
    ExtraRow {
        id: id.into(),
        kind: kind.into(),
        title: title.into(),
        detail: detail.into(),
        meta: meta.into(),
        on,
        primary,
    }
}

fn toast_import(ui: &App, state: &Shared, err: &str, fallback: &str) {
    let lang = state.borrow().lang.clone();
    let translated = t(&lang, err);
    if translated != err {
        notice(ui, translated);
        return;
    }
    if err.contains(' ') {
        notice(ui, err.to_string());
        return;
    }
    let key = import_toast_key(err, &translated, fallback);
    notice(ui, t(&lang, &key));
}

fn bump_import(state: &Shared) -> u64 {
    let mut st = state.borrow_mut();
    st.admin.import_gen = st.admin.import_gen.wrapping_add(1);
    st.admin.import_preparing = true;
    st.admin.import_gen
}

fn bump_apps(state: &Shared) -> u64 {
    let mut st = state.borrow_mut();
    st.admin.apps_gen = st.admin.apps_gen.wrapping_add(1);
    st.admin.apps_gen
}

fn file_mime(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        "application/zip"
    } else if lower.ends_with(".gz") || lower.ends_with(".tgz") {
        "application/gzip"
    } else if lower.ends_with(".csv") {
        "text/csv"
    } else {
        "application/octet-stream"
    }
}

fn stamp(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let iso = zocket_protocol::ts_string(Some(value));
    if iso.is_empty() {
        return String::new();
    }
    let Some(ms) = zocket_protocol::iso_millis(&iso) else {
        return iso;
    };
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or(iso)
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn text_path(doc: &Value, path: &str) -> String {
    doc.pointer(path)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn flag(doc: &Value, key: &str) -> bool {
    doc.get(key)
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}
