use kinana_core::{self as core, AgentInfo, Error, catalog::CatalogFilter, vault::Vault};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub struct Desktop {
    home: PathBuf,
    startup_error: Mutex<Option<Error>>,
    vault: Arc<Mutex<Vault>>,
    settings: Mutex<Option<Arc<SettingsJob>>>,
    scan: Mutex<Option<Arc<ScanJob>>>,
    import: Mutex<Option<Arc<ImportJob>>>,
    classification: Mutex<Option<Arc<ClassificationJob>>>,
    project: Mutex<Option<Arc<ProjectJob>>>,
    sources: Mutex<Option<Arc<SourceJob>>>,
    /// The control of the running «اقترح تحسينًا» call, while it runs.
    improvement: Mutex<Option<Arc<core::classify::ClassifyControl>>>,
}
impl Desktop {
    pub fn new(home: &Path) -> Self {
        // Existing state only: a fresh install writes nothing until the user
        // confirms a vault, and `init` creates the file then. A failure here
        // is reported by the first operation that needs the lease.
        if home.join(".kinana").is_dir() {
            let _ = core::state::ensure_lease_file(home);
        }
        Self {
            home: home.into(),
            startup_error: Mutex::new(core::state::index_path(home).err()),
            vault: Arc::new(Mutex::new(Vault::new(
                launch_root(home),
                core::state::index_path(home)
                    .unwrap_or_else(|_| home.join(".kinana").join(core::index::FILE_NAME)),
            ))),
            settings: Mutex::new(None),
            scan: Mutex::new(None),
            import: Mutex::new(None),
            classification: Mutex::new(None),
            project: Mutex::new(None),
            sources: Mutex::new(None),
            improvement: Mutex::new(None),
        }
    }
    fn selected_vault(&self) -> Result<std::sync::MutexGuard<'_, Vault>, Error> {
        // The state error read at launch is read again until its cause is
        // gone (for example a migration recovered from the CLI), instead of
        // failing every command until a restart (review 29).
        //
        // Desktop::new chose the root while that error was set, and the same
        // cause can make preferred_vault fail, so the root may be the default
        // vault instead of the user's. Root and index path are resolved again
        // together, as a fresh launch and bootstrap do. If the saved choice
        // still cannot be read the error stays: no command runs on a vault
        // the user may not have chosen (cross-review of 29).
        let mut startup_error = self.startup_error.lock().map_err(|_| busy())?;
        if startup_error.is_some() {
            let resolved = core::state::index_path(&self.home).and_then(|index_path| {
                Ok(Vault::new(
                    core::settings::preferred_vault(&self.home)?,
                    index_path,
                ))
            });
            match resolved {
                Ok(vault) => {
                    *self.vault.lock().map_err(|_| busy())? = vault;
                    *startup_error = None;
                }
                Err(error) => {
                    *startup_error = Some(error.clone());
                    return Err(error);
                }
            }
        }
        drop(startup_error);
        self.vault.lock().map_err(|_| busy())
    }
    fn vault(&self) -> Result<Vault, Error> {
        let mut selected = self.selected_vault()?;
        let vault = selected.connected()?;
        *selected = vault.clone();
        Ok(vault)
    }
    pub(crate) fn close_vault(&self) {
        if let Ok(mut active) = self.vault.lock() {
            let location = active.location().to_path_buf();
            *active = Vault::new(location, active.index_path.clone());
        }
    }
}
/// The vault a launch works on: the saved choice, else the default (the
/// same rule as `inspect`, which bootstrap reports to the window).
fn launch_root(home: &Path) -> PathBuf {
    core::settings::preferred_vault(home).unwrap_or_else(|_| core::settings::default_vault(home))
}
fn busy() -> Error {
    Error::new("BUSY", "Another operation is using the vault")
}
pub(crate) fn home() -> Result<PathBuf, Error> {
    // Test-only app data isolation; the provider CLI retains its normal HOME/auth.
    #[cfg(feature = "e2e")]
    if let Some(home) =
        std::env::var_os("KINANA_E2E_HOME").or_else(|| std::env::var_os("SKILLSBOX_E2E_HOME"))
    {
        return Ok(home.into());
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| Error::new("HOME_NOT_SET", "Home directory is unavailable"))
}
async fn work<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| Error::new("DESKTOP_WORKER_FAILED", e.to_string()))?
}
#[derive(Serialize)]
pub struct Bootstrap {
    #[cfg(feature = "e2e")]
    test_pid: u32,
    version: &'static str,
    agents: Vec<AgentInfo>,
    home: PathBuf,
    vault: PathBuf,
    first_run: bool,
    startup_error: Option<Error>,
    /// The router names a CLI path that is no longer this app's: the app
    /// moved. The window offers the router preview; nothing is written here.
    router_moved: Option<RouterMoved>,
    /// Stored audits made by older rules, while the user has not answered the
    /// re-audit prompt on this computer (0.3). Computed by reading only.
    audit_rules: Option<AuditRules>,
}
#[derive(Serialize)]
pub struct AuditRules {
    older: usize,
    rules_version: u32,
}
#[derive(Serialize)]
pub struct RouterMoved {
    from: String,
    to: String,
}
fn inspect(home: &Path) -> Bootstrap {
    let preference = core::settings::preferred_vault(home);
    let root = preference
        .as_ref()
        .cloned()
        .unwrap_or_else(|_| core::settings::default_vault(home));
    let audit_rules = core::settings::audit_rules_prompt(home, &root)
        .ok()
        .flatten()
        .map(|older| AuditRules {
            older,
            rules_version: core::audit::RULES_VERSION,
        });
    Bootstrap {
        #[cfg(feature = "e2e")]
        test_pid: std::process::id(),
        home: home.into(),
        first_run: !root.join("box.toml").exists()
            && !core::state::index_path(home)
                .is_ok_and(|index| Vault::has_network_connection(&root, &index)),
        vault: root,
        startup_error: preference.err(),
        version: env!("CARGO_PKG_VERSION"),
        agents: core::agents::detect(home),
        router_moved: core::router::relocation(home).map(|(from, to)| RouterMoved { from, to }),
        audit_rules,
    }
}
/// The user answered the start prompt (opened the preview or chose "not
/// now"). Only this click writes; stored audits are not touched.
#[tauri::command]
pub async fn answer_audit_rules_prompt() -> Result<(), Error> {
    let home = home()?;
    work(move || core::settings::record_audit_rules_prompt(&home)).await
}
#[tauri::command]
pub fn bootstrap() -> Result<Bootstrap, Error> {
    Ok(inspect(&home()?))
}
#[tauri::command]
pub async fn catalog(
    state: tauri::State<'_, Desktop>,
    filter: CatalogFilter,
) -> Result<serde_json::Value, Error> {
    let v = state.vault()?;
    work(move || {
        // The first thing the window asks for, and never a preview: build
        // this version's index here after an upgrade from the 0.1.0 beta.
        // Best effort; a failure shows up as the index state of later commands.
        let _ = core::index::ensure_built(&v);
        core::diagnostics::catalog(&core::catalog::list(&v, &filter)?)
    })
    .await
}
fn vault_switch_allowed(state: &Desktop) -> Result<(), Error> {
    if state.import.lock().map_err(|_| busy())?.is_some() {
        return Err(busy());
    }
    // A finished classification, project job or source check left in its
    // slot (its dialog closed first) is free, as for a new job (review 28);
    // only a running one refuses the switch (cross-review of 28 and 43).
    if !classification_slot_available(state.classification.lock().map_err(|_| busy())?.as_deref())?
    {
        return Err(busy());
    }
    if !project_slot_available(state.project.lock().map_err(|_| busy())?.as_deref())? {
        return Err(busy());
    }
    if !source_slot_available(state.sources.lock().map_err(|_| busy())?.as_deref())? {
        return Err(busy());
    }
    // A running «اقترح تحسينًا» call saves its proposal for the vault it
    // started with.
    if state.improvement.lock().map_err(|_| busy())?.is_some() {
        return Err(busy());
    }
    // A running settings save sets the active vault when it finishes, and a
    // running scan import writes into the vault it started with (review 43).
    // A finished scan stays in its slot by design and does not block.
    if let Some(job) = state.settings.lock().map_err(|_| busy())?.as_ref()
        && !job.result.lock().map_err(|_| busy())?.done
    {
        return Err(busy());
    }
    if let Some(job) = state.scan.lock().map_err(|_| busy())?.as_ref()
        && !job.result.lock().map_err(|_| busy())?.done
    {
        return Err(busy());
    }
    Ok(())
}
#[tauri::command]
pub async fn connect_vault(
    state: tauri::State<'_, Desktop>,
    path: PathBuf,
) -> Result<serde_json::Value, Error> {
    connect(&state, path)
}
fn connect(state: &Desktop, path: PathBuf) -> Result<serde_json::Value, Error> {
    vault_switch_allowed(state)?;
    // The vault the user connects replaces the root a launch error may have
    // left; the error is cleared with it, or the next command would resolve
    // the root again and leave this vault (cross-review of 29).
    let mut startup_error = state.startup_error.lock().map_err(|_| busy())?;
    let v = Vault::connect(path, core::state::index_path(&state.home)?)?;
    let _ = core::index::ensure_built(&v);
    let report = core::catalog::list(&v, &CatalogFilter::default())?;
    *state.vault.lock().map_err(|_| busy())? = v;
    *startup_error = None;
    core::diagnostics::catalog(&report)
}
#[tauri::command]
pub async fn skill_detail(
    state: tauri::State<'_, Desktop>,
    id: String,
) -> Result<serde_json::Value, Error> {
    let v = state.vault()?;
    work(move || {
        let mut detail = core::diagnostics::detail(&core::catalog::detail(&v, &id)?)?;
        // KIN-27: every new sentence of a pending description with the
        // result of its quote, for «إظهار الفروق».
        let support = core::review::pending_support(&v, &id)?;
        if !support.is_empty() {
            detail["description_support"] = serde_json::to_value(support)
                .map_err(|error| Error::new("JSON_ERROR", error.to_string()))?;
        }
        // Decision أ (owner, 2026-12-08): the build would refuse accepting
        // the pending description (risky while projects link the skill), so
        // the window names the projects and keeps «اعتماد» off.
        if let Ok(Some(paths)) = core::review::accept_exposed(&v, &id) {
            detail["description_accept_blocked"] = serde_json::json!({
                "reason_code": core::improvement::approve::STAGE_EXPOSED,
                "linked_projects": paths,
            });
        }
        // KIN-27 item 5: approved automatically and not reviewed since.
        if core::review::auto_approved_unreviewed(&v, &id).unwrap_or(false) {
            detail["auto_approved_unreviewed"] = true.into();
        }
        match core::classification_history::skipped(&v, &id) {
            Ok(Some(skipped)) => {
                detail["skipped_classification"] = serde_json::to_value(skipped)
                    .map_err(|error| Error::new("JSON_ERROR", error.to_string()))?;
            }
            Ok(None) => {}
            Err(_) => {
                detail["classification_history_unavailable"] = true.into();
            }
        }
        Ok(detail)
    })
    .await
}
#[tauri::command]
pub async fn pin_skill(
    state: tauri::State<'_, Desktop>,
    id: String,
    pinned: bool,
) -> Result<core::PinReport, Error> {
    let v = state.vault()?;
    work(move || core::edit::set_pinned(&v, &id, pinned, false)).await
}
/// 0.6 skill health: the skill's levels, reports (with their text, shown
/// raw by the window), C18 and evals.json. Read only.
#[tauri::command]
pub async fn skill_health(
    state: tauri::State<'_, Desktop>,
    id: String,
) -> Result<core::skill_health::Health, Error> {
    let v = state.vault()?;
    work(move || core::skill_health::health(&v, &id, true)).await
}
/// C18 for activating one skill for one agent (the activation preview's
/// status line): the per-skill rules plus that agent's activation notes.
#[tauri::command]
pub async fn skill_load(
    state: tauri::State<'_, Desktop>,
    id: String,
    agent: String,
) -> Result<Vec<core::agent_load::AgentLoad>, Error> {
    let v = state.vault()?;
    work(move || {
        let dir = core::skill_health::health_skill_dir(&v, &id)?;
        core::agent_load::check_for_activation(&dir, &agent)
    })
    .await
}
/// Every registered project and agent above level 0.
#[tauri::command]
pub async fn health_levels(
    state: tauri::State<'_, Desktop>,
) -> Result<Vec<core::skill_health::LevelEntry>, Error> {
    let v = state.vault()?;
    work(move || core::skill_health::levels(&v)).await
}
/// Raise a registered project and agent to level 1 after the consent dialog
/// (`acknowledged`). Lowering goes through `preview_health_off` and
/// `confirm_health_off`, so the window always shows what is removed.
#[tauri::command]
pub async fn set_health_level(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
    level: u8,
    acknowledged: bool,
) -> Result<core::skill_health::LevelReport, Error> {
    let v = state.vault()?;
    work(move || core::skill_health::set_level(&v, &project, &agent, level, acknowledged)).await
}
/// How many reports lowering a project and agent to level 0 removes, and the
/// token that confirms it.
#[tauri::command]
pub async fn preview_health_off(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
) -> Result<core::skill_health::HealthOffPreview, Error> {
    let v = state.vault()?;
    work(move || core::skill_health::preview_health_off(&v, &project, &agent)).await
}
/// Lower to level 0 and remove those reports, if the preview still holds.
#[tauri::command]
pub async fn confirm_health_off(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
    confirmation: String,
) -> Result<core::skill_health::LevelReport, Error> {
    let v = state.vault()?;
    work(move || core::skill_health::confirm_health_off(&v, &project, &agent, &confirmation)).await
}
/// 0.7 level 1, option B: whether Kinana's line in the project's
/// `CLAUDE.local.md` is offered for this agent, and what is recorded.
#[tauri::command]
pub async fn health_line_status(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
) -> Result<core::skill_health_line::LineStatus, Error> {
    let v = state.vault()?;
    work(move || core::skill_health_line::status(&v, &project, &agent)).await
}
/// What writing the line would do, for the consent dialog, and its token.
/// The line is written from the app only: no CLI command writes it.
#[tauri::command]
pub async fn preview_health_line(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
) -> Result<core::skill_health_line::WritePreview, Error> {
    let v = state.vault()?;
    let home = home()?;
    work(move || core::skill_health_line::preview_write(&v, &home, &project, &agent)).await
}
/// Write the line, if the file and the record still match the preview.
#[tauri::command]
pub async fn confirm_health_line(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
    confirmation: String,
) -> Result<core::skill_health_line::LineReport, Error> {
    let v = state.vault()?;
    let home = home()?;
    work(move || core::skill_health_line::confirm_write(&v, &home, &project, &agent, &confirmation))
        .await
}
/// What removing Kinana's line would do, and its token.
#[tauri::command]
pub async fn preview_health_line_removal(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
) -> Result<core::skill_health_line::RemovePreview, Error> {
    let v = state.vault()?;
    work(move || core::skill_health_line::preview_remove(&v, &project, &agent)).await
}
/// Remove exactly the bytes Kinana inserted, if they still match the record
/// and the file still matches the preview.
#[tauri::command]
pub async fn confirm_health_line_removal(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
    agent: String,
    confirmation: String,
) -> Result<core::skill_health_line::LineReport, Error> {
    let v = state.vault()?;
    work(move || core::skill_health_line::confirm_remove(&v, &project, &agent, &confirmation)).await
}
#[tauri::command]
pub async fn category_skill(
    state: tauri::State<'_, Desktop>,
    id: String,
    category: String,
) -> Result<core::EditResult, Error> {
    let v = state.vault()?;
    work(move || core::edit::set_category(&v, &id, &category, false)).await
}
#[tauri::command]
pub async fn review_skill(
    state: tauri::State<'_, Desktop>,
    id: String,
    decision: String,
    shown: Option<String>,
) -> Result<core::ReviewReport, Error> {
    let v = state.vault()?;
    let decision = match decision.as_str() {
        "accept" => core::ReviewDecision::Accept,
        "reject" => core::ReviewDecision::Reject,
        "original" => core::ReviewDecision::Original,
        "keep" => core::ReviewDecision::Keep,
        _ => {
            return Err(Error::new(
                "INVALID_ARGUMENTS",
                "Choose accept, reject, original or keep",
            ));
        }
    };
    // An accept is bound to the pending text the panel showed (review 0.7, 05).
    work(move || core::review::review_shown(&v, &id, decision, false, shown.as_deref())).await
}
/// Every pending description, read only, for the batch review list.
#[tauri::command]
pub async fn pending_descriptions(
    state: tauri::State<'_, Desktop>,
) -> Result<Vec<core::review::PendingDescription>, Error> {
    let v = state.vault()?;
    work(move || core::review::pending(&v)).await
}
/// Read-only preview of accepting several pending descriptions together.
#[tauri::command]
pub async fn preview_accept_descriptions(
    state: tauri::State<'_, Desktop>,
    ids: Vec<String>,
) -> Result<core::BatchReviewReport, Error> {
    let v = state.vault()?;
    work(move || core::review::accept_many(&v, &ids, None, true)).await
}
/// Accepts exactly the previewed batch in one commit; a changed state refuses
/// the token with `REVIEW_PREVIEW_CHANGED`.
#[tauri::command]
pub async fn accept_descriptions(
    state: tauri::State<'_, Desktop>,
    ids: Vec<String>,
    token: String,
) -> Result<core::BatchReviewReport, Error> {
    let v = state.vault()?;
    work(move || core::review::accept_many(&v, &ids, Some(&token), false)).await
}
#[tauri::command]
pub async fn undo_vault(state: tauri::State<'_, Desktop>) -> Result<core::UndoReport, Error> {
    let v = state.vault()?;
    work(move || v.undo(false)).await
}
/// Undoes the automatic description approval of a classification run, only
/// while its commit is still the latest vault change (0.3, r5): another
/// change after it is never reverted in its place.
#[tauri::command]
pub async fn undo_auto_approval(
    state: tauri::State<'_, Desktop>,
    commit: String,
) -> Result<core::UndoReport, Error> {
    let v = state.vault()?;
    // One call bound to the commit: a commit landing after a separate
    // check could otherwise be reverted in its place (review 0.7, 06).
    work(move || v.undo_expecting(false, Some(&commit))).await
}
/// Pi's providers and models from Pi itself (`pi --list-models`) behind the
/// classification checks; read only, no text sent (0.3, r5).
#[tauri::command]
pub async fn pi_models(
    state: tauri::State<'_, Desktop>,
    unreviewed: Option<String>,
) -> Result<core::agent_runner::pi::PiModelList, Error> {
    let v = state.vault()?;
    // 0.7: an unreviewed Pi lists its models only isolated (no network),
    // after the user confirmed that exact version in the Pi section.
    work(move || core::agent_runner::pi::list_models(&v, unreviewed.as_deref())).await
}

fn classify_options(
    id: Option<String>,
    all: Option<bool>,
    pending: Option<bool>,
    ids: Option<Vec<String>>,
    agent: String,
    dry_run: bool,
) -> core::ClassifyOptions {
    // After a stop the window continues with exactly the remaining skills,
    // never the whole vault again (review of 18ea598, finding 1).
    let pending = ids.is_none() && pending.unwrap_or(false);
    let (ids, all) = match ids {
        Some(ids) => (ids, false),
        None => (id.into_iter().collect(), all.unwrap_or(false)),
    };
    core::ClassifyOptions {
        ids,
        all,
        pending,
        agent,
        confirmed: true,
        dry_run,
        ..Default::default()
    }
}
/// The saved agent, or the user's explicit choice from the window after
/// Codex was refused or `auto` stopped (only Claude or keywords). The window
/// sends back the agent its preview used; a saved agent that changed since
/// is refused instead of running another behaviour (0.3).
fn chosen_agent(v: &Vault, choice: Option<String>, batch_choice: bool) -> Result<String, Error> {
    let saved = v.config()?.classification_agent;
    match choice.as_deref() {
        None => Ok(saved),
        Some(agent @ ("claude" | "keywords")) => Ok(agent.to_owned()),
        Some(agent @ ("auto" | "pi")) if batch_choice => Ok(agent.to_owned()),
        Some(agent) if agent == saved => Ok(saved),
        Some(_) => Err(Error::decision(
            "CLASSIFY_AGENT_CHANGED",
            "The classification agent changed after the preview; review the new preview",
        )),
    }
}
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn preview_classify(
    state: tauri::State<'_, Desktop>,
    id: Option<String>,
    all: Option<bool>,
    pending: Option<bool>,
    ids: Option<Vec<String>>,
    agent: Option<String>,
    batch_choice: Option<bool>,
    pi_unreviewed: Option<String>,
    pi_resume: Option<bool>,
) -> Result<serde_json::Value, Error> {
    let v = state.vault()?;
    let agent = chosen_agent(&v, agent, batch_choice.unwrap_or(false))?;
    work(move || {
        let mut options = classify_options(id, all, pending, ids, agent.clone(), true);
        options.pi_unreviewed = pi_unreviewed;
        options.pi_resume = pi_resume.unwrap_or(false);
        let report = core::classify::classify(&v, &options)?;
        core::diagnostics::classification_preview(&report, &agent)
    })
    .await
}
struct ClassificationJob {
    control: core::classify::ClassifyControl,
    state: Mutex<ClassificationState>,
}
#[derive(Default)]
struct ClassificationState {
    report: Option<core::ClassifyReport>,
    error: Option<Error>,
    done: bool,
}
#[derive(Serialize)]
pub struct ClassificationStatus {
    report: Option<serde_json::Value>,
    error: Option<serde_json::Value>,
    done: bool,
    committing: bool,
    progress: core::classify::ClassifyProgress,
}
/// A finished classification only waits for its dialog to read and clear
/// it (cancel_classify). If that dialog closed before its start returned,
/// the job stayed; it may be replaced, as a project job (review 28). A
/// running one keeps the slot.
fn classification_slot_available(previous: Option<&ClassificationJob>) -> Result<bool, Error> {
    match previous {
        Some(job) => Ok(job.state.lock().map_err(|_| busy())?.done),
        None => Ok(true),
    }
}
/// The classification slot for a new start, held locked; busy while a
/// classification runs (start_classify; the test calls it as connect's).
fn classification_slot(
    state: &Desktop,
) -> Result<std::sync::MutexGuard<'_, Option<Arc<ClassificationJob>>>, Error> {
    let current = state.classification.lock().map_err(|_| busy())?;
    if !classification_slot_available(current.as_deref())? {
        return Err(busy());
    }
    Ok(current)
}
/// The options of a confirmed start from the window.
#[allow(clippy::too_many_arguments)]
fn start_options(
    id: Option<String>,
    all: Option<bool>,
    pending: Option<bool>,
    ids: Option<Vec<String>>,
    agent: String,
    confirmed: bool,
    pi_confirmation: Option<String>,
    pi_unreviewed: Option<String>,
) -> core::ClassifyOptions {
    let mut options = classify_options(id, all, pending, ids, agent, false);
    options.confirmed = confirmed;
    // 02 (owner, 2026-12-02): the window sends a Pi confirmation only from
    // its approval box («وافق وصنّف عبر Pi»), so this start is the resume
    // the user approved for Pi: core sends the remaining skills to Pi
    // directly, without starting Claude.
    options.pi_resume = pi_confirmation.is_some();
    // The Pi confirmation the user accepted in the window (0.3); core
    // refuses one for other settings or skills before any call.
    options.pi_confirmation = pi_confirmation;
    // 0.7: the unreviewed Pi version the user confirmed in the window
    // after its warning; core still checks every condition first.
    options.pi_unreviewed = pi_unreviewed;
    options
}
// The window's named invoke arguments are the IPC contract.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn start_classify(
    state: tauri::State<'_, Desktop>,
    id: Option<String>,
    all: Option<bool>,
    pending: Option<bool>,
    estimate: core::TokenEstimate,
    confirmed: bool,
    ids: Option<Vec<String>>,
    agent: Option<String>,
    batch_choice: Option<bool>,
    pi_confirmation: Option<String>,
    pi_unreviewed: Option<String>,
) -> Result<(), Error> {
    let mut current = classification_slot(&state)?;
    let v = state.vault()?;
    let agent = chosen_agent(&v, agent, batch_choice.unwrap_or(false))?;
    let job = Arc::new(ClassificationJob {
        control: Default::default(),
        state: Mutex::new(Default::default()),
    });
    *current = Some(job.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let options = start_options(
            id,
            all,
            pending,
            ids,
            agent,
            confirmed,
            pi_confirmation,
            pi_unreviewed,
        );
        let result = core::classify::classify_confirmed(&v, &options, &estimate, &job.control);
        let mut s = job.state.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(report) => s.report = Some(report),
            Err(error) => s.error = Some(error),
        }
        s.done = true;
    });
    Ok(())
}
#[tauri::command]
pub fn classify_status(state: tauri::State<'_, Desktop>) -> Result<ClassificationStatus, Error> {
    let job = state
        .classification
        .lock()
        .map_err(|_| busy())?
        .clone()
        .ok_or_else(|| Error::new("NO_CLASSIFICATION", "No classification is running"))?;
    let s = job.state.lock().map_err(|_| busy())?;
    Ok(ClassificationStatus {
        report: s
            .report
            .as_ref()
            .map(core::diagnostics::classification)
            .transpose()
            .map_err(|e| Error::new("SERIALIZE_ERROR", e.to_string()))?,
        error: s
            .error
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| Error::new("SERIALIZE_ERROR", e.to_string()))?,
        done: s.done,
        committing: job.control.is_committing(),
        progress: job.control.progress(),
    })
}
#[tauri::command]
pub fn cancel_classify(state: tauri::State<'_, Desktop>) -> Result<bool, Error> {
    let mut current = state.classification.lock().map_err(|_| busy())?;
    // A running job stops before its next skill and saves the completed ones;
    // it stays so classify_status can report how far it got. A finished job
    // is cleared.
    if let Some(job) = current.as_ref()
        && !job.state.lock().map_err(|_| busy())?.done
    {
        return Ok(job.control.cancel());
    }
    *current = None;
    Ok(true)
}

/// The only Finder entry point. No frontend path, file/URL opening, plugin registration or opener capability.
#[tauri::command]
pub async fn reveal_skill_folder(
    state: tauri::State<'_, Desktop>,
    id: String,
) -> Result<(), Error> {
    let v = state.vault()?;
    work(move || {
        let directory = core::catalog::skill_directory(&v, &id)?;
        reveal(&id, directory)
    })
    .await
}
#[cfg(not(feature = "e2e"))]
fn reveal(_id: &str, directory: PathBuf) -> Result<(), Error> {
    tauri_plugin_opener::reveal_item_in_dir(directory)
        .map_err(|e| Error::new("REVEAL_FAILED", e.to_string()))
}
/// .e2e builds only (owner decision 2026-11-30): Finder is never opened, so
/// the focus watcher stays as it is. The folder that would have been shown is
/// appended to the runner's log, and the test checks it. Without the log the
/// request fails. Release builds do not compile this.
#[cfg(feature = "e2e")]
fn reveal(id: &str, directory: PathBuf) -> Result<(), Error> {
    use std::io::Write;
    let failed = |e: String| Error::new("REVEAL_FAILED", e);
    let log = std::env::var_os("KINANA_E2E_REVEAL_LOG")
        .ok_or_else(|| failed("KINANA_E2E_REVEAL_LOG is not set".into()))?;
    let line = serde_json::json!({"id": id, "path": directory}).to_string();
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut file| writeln!(file, "{line}"))
        .map_err(|e| failed(e.to_string()))
}
#[tauri::command]
pub async fn vault_bundles(
    state: tauri::State<'_, Desktop>,
) -> Result<Vec<core::bundles::BundleView>, Error> {
    let v = state.vault()?;
    work(move || Ok(core::bundles::views(&v, core::bundles::list(&v)?))).await
}
#[tauri::command]
pub async fn vault_groups(state: tauri::State<'_, Desktop>) -> Result<serde_json::Value, Error> {
    let v = state.vault()?;
    work(move || core::diagnostics::groups(&core::groups::discover(&v)?)).await
}
/// 0.6 V2: overlap pairs the user skipped, still applying to the current
/// content. Local state only; the vault and Git are not touched.
#[tauri::command]
pub async fn vault_pair_skips(
    state: tauri::State<'_, Desktop>,
) -> Result<Vec<core::pair_skips::SkippedPair>, Error> {
    let v = state.vault()?;
    work(move || core::pair_skips::skipped(&v)).await
}
#[tauri::command]
pub async fn skip_pair(state: tauri::State<'_, Desktop>, ids: [String; 2]) -> Result<(), Error> {
    let v = state.vault()?;
    work(move || core::pair_skips::skip(&v, &ids[0], &ids[1])).await
}
#[tauri::command]
pub async fn restore_pair(state: tauri::State<'_, Desktop>, ids: [String; 2]) -> Result<(), Error> {
    let v = state.vault()?;
    work(move || core::pair_skips::restore(&v, &ids[0], &ids[1])).await
}
#[tauri::command]
pub async fn save_bundle(
    state: tauri::State<'_, Desktop>,
    bundle: core::Bundle,
    editing: bool,
    dry_run: bool,
) -> Result<serde_json::Value, Error> {
    let v = state.vault()?;
    work(move || {
        let name = bundle.name.clone();
        core::diagnostics::bundle(&core::bundles::save_definition(
            &v,
            editing.then_some(name.as_str()),
            bundle,
            dry_run,
        )?)
    })
    .await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportSelection {
    pub reviewed: std::collections::BTreeMap<std::path::PathBuf, (String, String)>,
    pub select: Vec<String>,
    pub allow_risky: bool,
    pub suffix: Option<String>,
    /// Scan only: the chosen version for each name found with different contents.
    #[serde(default)]
    pub primary: Vec<String>,
    #[serde(default)]
    pub descriptions: std::collections::BTreeMap<PathBuf, String>,
    pub approval_token: Option<String>,
}
impl ImportSelection {
    fn verify_preview(&self, report: Option<&core::ImportReport>) -> Result<(), Error> {
        let changed = || {
            Error::decision(
                "IMPORT_PREVIEW_CHANGED",
                "Review a new import preview before confirming.",
            )
        };
        let report = report.ok_or_else(changed)?;
        if self.select.is_empty() || self.select.len() != self.reviewed.len() {
            return Err(changed());
        }
        let shown: std::collections::BTreeMap<_, _> =
            report.items.iter().map(|i| (&i.path, i)).collect();
        for path in &self.select {
            let path = PathBuf::from(path);
            let item = shown.get(&path).ok_or_else(changed)?;
            let (hash, token) = self.reviewed.get(&path).ok_or_else(changed)?;
            if item.content_hash.as_ref() != Some(hash) || item.review_token.as_ref() != Some(token)
            {
                return Err(changed());
            }
        }
        Ok(())
    }

    fn approval_token(&self) -> Result<String, Error> {
        core::import::scan_selection_token(
            &self.reviewed,
            &self.select,
            &self.primary,
            self.allow_risky,
            &self.descriptions,
        )
    }

    fn options(&self, dry_run: bool) -> core::ImportOptions {
        core::ImportOptions {
            dry_run,
            reviewed: Some(self.reviewed.clone()),
            select: self.select.clone(),
            allow_risky: self.allow_risky,
            id_suffix: self.suffix.clone(),
            primary: self.primary.clone(),
            descriptions: self.descriptions.clone(),
            ..Default::default()
        }
    }
}
#[tauri::command]
pub async fn preview_import(
    state: tauri::State<'_, Desktop>,
    input: String,
) -> Result<serde_json::Value, Error> {
    let v = state.vault()?;
    let h = home()?;
    work(move || {
        core::diagnostics::import(&core::import::add(
            &v,
            &input,
            &core::state::directory(&h)?.join("imports"),
            &core::ImportOptions {
                dry_run: true,
                ..Default::default()
            },
        )?)
    })
    .await
}
struct ImportJob {
    control: core::import::ImportControl,
    state: Mutex<ImportState>,
    vault: Vault,
    input: String,
}
struct ImportState {
    source: Option<core::sources::PreparedSource>,
    report: Option<core::ImportReport>,
    error: Option<Error>,
    done: bool,
}
#[derive(Serialize)]
pub struct ImportStatus {
    prepared: bool,
    stage: String,
    done: bool,
    report: Option<serde_json::Value>,
    error: Option<serde_json::Value>,
}
fn claim_import(
    current: &mut Option<Arc<ImportJob>>,
    vault: Vault,
    input: String,
    home: &Path,
) -> Result<(Arc<ImportJob>, PathBuf), Error> {
    if current.is_some() {
        return Err(busy());
    }
    // Before the slot is taken: a failure here must not leave a job with no
    // worker, which kept every retry BUSY (review 42).
    let import_directory = core::state::directory(home)?.join("imports");
    let job = Arc::new(ImportJob {
        control: Default::default(),
        state: Mutex::new(ImportState {
            source: None,
            report: None,
            error: None,
            done: false,
        }),
        vault,
        input,
    });
    *current = Some(job.clone());
    Ok((job, import_directory))
}
#[tauri::command]
pub fn prepare_import(state: tauri::State<'_, Desktop>, input: String) -> Result<(), Error> {
    let mut current = state.import.lock().map_err(|_| busy())?;
    let vault = state.vault()?;
    let (job, import_directory) = claim_import(&mut current, vault, input, &home()?)?;
    tauri::async_runtime::spawn_blocking(move || {
        let result =
            core::import::prepare_source(&job.vault, &job.input, &import_directory, &job.control)
                .and_then(|source| {
                    let report = core::import::add_prepared(
                        &job.vault,
                        &job.input,
                        &source,
                        &core::ImportOptions {
                            dry_run: true,
                            ..Default::default()
                        },
                        Some(&job.control),
                    )?;
                    Ok((source, report))
                });
        let mut s = job.state.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok((source, report)) => {
                s.source = Some(source);
                s.report = Some(report);
            }
            Err(error) => s.error = Some(error),
        }
        s.done = true;
    });
    Ok(())
}
#[tauri::command]
pub fn import_status(state: tauri::State<'_, Desktop>) -> Result<ImportStatus, Error> {
    let job = state
        .import
        .lock()
        .map_err(|_| busy())?
        .clone()
        .ok_or_else(|| Error::new("NO_IMPORT", "No prepared import"))?;
    import_job_status(&job)
}
fn import_job_status(job: &ImportJob) -> Result<ImportStatus, Error> {
    let s = job.state.lock().map_err(|_| busy())?;
    Ok(ImportStatus {
        prepared: s.source.is_some(),
        stage: job.control.progress(),
        done: s.done,
        // While the import saves, the job still holds the preview for the
        // checks of its confirmation. The window has it already.
        report: s
            .report
            .as_ref()
            .filter(|_| s.done)
            .map(core::diagnostics::import)
            .transpose()
            .map_err(|e| Error::new("SERIALIZE_ERROR", e.to_string()))?,
        error: s
            .error
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| Error::new("SERIALIZE_ERROR", e.to_string()))?,
    })
}
#[tauri::command]
pub fn cancel_import(state: tauri::State<'_, Desktop>) -> Result<bool, Error> {
    let mut current = state.import.lock().map_err(|_| busy())?;
    let Some(job) = current.as_ref() else {
        return Ok(true);
    };
    if job.state.lock().map_err(|_| busy())?.done {
        *current = None;
        return Ok(true);
    }
    if !job.control.cancel() {
        return Ok(false);
    }
    // Dropping the UI session also drops any prepared source after its worker finishes.
    *current = None;
    Ok(true)
}
#[tauri::command]
pub fn commit_import(
    state: tauri::State<'_, Desktop>,
    selection: ImportSelection,
) -> Result<(), Error> {
    let job = state
        .import
        .lock()
        .map_err(|_| busy())?
        .clone()
        .ok_or_else(|| Error::new("NO_IMPORT", "No prepared import"))?;
    {
        let mut s = job.state.lock().map_err(|_| busy())?;
        if !s.done || s.source.is_none() {
            return Err(busy());
        }
        selection.verify_preview(s.report.as_ref())?;
        s.done = false;
        s.error = None;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let source = job
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .source
            .take();
        let result = source
            .as_ref()
            .ok_or_else(|| Error::new("NO_IMPORT", "Prepared source missing"))
            .and_then(|source| {
                core::import::add_prepared(
                    &job.vault,
                    &job.input,
                    source,
                    &selection.options(false),
                    Some(&job.control),
                )
            });
        let mut s = job.state.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(report) => s.report = Some(report),
            Err(error) => {
                let _ = job.control.stage("inspecting");
                s.source = source;
                s.error = Some(error);
            }
        }
        s.done = true;
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_uses_core_agent_detection_without_creating_home() {
        let home =
            std::env::temp_dir().join(format!("kinana-desktop-readonly-{}", std::process::id()));
        assert!(!home.exists());
        let actual = inspect(&home);
        let expected = core::agents::detect(&home);
        assert_eq!(
            serde_json::to_value(actual.agents).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
        assert_eq!(actual.version, env!("CARGO_PKG_VERSION"));
        assert!(actual.audit_rules.is_none());
        assert!(!home.exists(), "read-only bootstrap created files");
    }

    /// Review 29: the state error read at launch (here an unfinished
    /// migration) was cached and returned by every command until restart,
    /// even after its cause was gone.
    #[test]
    fn startup_state_error_clears_when_its_cause_is_gone() {
        let home = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-desktop-startup-error-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&home).unwrap();
        let marker = home.join(".kinana-migrating.json");
        std::fs::write(&marker, "{}").unwrap();
        let desktop = Desktop::new(&home);
        let Err(error) = desktop.vault() else {
            panic!("an unfinished migration was ignored");
        };
        assert_eq!(error.code, "MIGRATION_INCOMPLETE");
        std::fs::remove_file(&marker).unwrap();
        let vault = desktop
            .vault()
            .expect("the error stayed after its cause was gone");
        assert_eq!(vault.index_path, core::state::index_path(&home).unwrap());
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Cross-review of 29: Desktop::new fell back to the default vault
    /// because preferred_vault failed on the same unfinished migration, and
    /// clearing the error kept that root: the window showed the chosen vault
    /// while commands ran on ~/KinanaVault.
    #[test]
    fn cleared_startup_error_works_on_the_vault_bootstrap_reports() {
        let home = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-desktop-startup-root-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(home.join(".kinana")).unwrap();
        let chosen = home.join("Chosen Vault");
        std::fs::write(
            home.join(".kinana/desktop.toml"),
            format!("version = 1\nvault = {:?}\n", chosen.to_str().unwrap()),
        )
        .unwrap();
        let marker = home.join(".kinana-migrating.json");
        std::fs::write(&marker, "{}").unwrap();
        let desktop = Desktop::new(&home);
        assert!(desktop.vault().is_err());
        std::fs::remove_file(&marker).unwrap();
        let reported = inspect(&home);
        let vault = desktop.vault().expect("error cleared");
        std::fs::remove_dir_all(&home).unwrap();
        assert!(reported.startup_error.is_none());
        assert_eq!(reported.vault, chosen);
        assert_eq!(
            vault.root, reported.vault,
            "after recovery the commands work on another vault than bootstrap reports"
        );
        assert_eq!(
            vault.index_path,
            home.join(".kinana").join(core::index::FILE_NAME)
        );
    }

    /// Cross-review of 29: while the saved choice cannot be read, the error
    /// stays instead of running on the default vault.
    #[test]
    fn unreadable_vault_choice_keeps_the_startup_error() {
        let home = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-desktop-startup-choice-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(home.join(".kinana")).unwrap();
        let preferences = home.join(".kinana/desktop.toml");
        std::fs::write(&preferences, "version = 2\nvault = \"/elsewhere\"\n").unwrap();
        let marker = home.join(".kinana-migrating.json");
        std::fs::write(&marker, "{}").unwrap();
        let desktop = Desktop::new(&home);
        std::fs::remove_file(&marker).unwrap();
        let refused = desktop.vault().map(|v| v.root);
        let chosen = home.join("Chosen Vault");
        std::fs::write(
            &preferences,
            format!("version = 1\nvault = {:?}\n", chosen.to_str().unwrap()),
        )
        .unwrap();
        let recovered = desktop.vault().map(|v| v.root);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(
            refused
                .expect_err("ran on a vault the user did not choose")
                .code,
            "INVALID_DESKTOP_PREFERENCES"
        );
        assert_eq!(recovered.expect("the choice is readable again"), chosen);
    }

    /// Cross-review of 29: a vault connected after the cause is gone clears
    /// the launch error; otherwise the next command resolved the root again
    /// and left the connected vault.
    #[test]
    fn connected_vault_survives_a_cleared_startup_error() {
        let home = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-desktop-startup-connect-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(home.join(".kinana")).unwrap();
        let chosen = home.join("Chosen Vault");
        std::fs::write(
            home.join(".kinana/desktop.toml"),
            format!("version = 1\nvault = {:?}\n", chosen.to_str().unwrap()),
        )
        .unwrap();
        let marker = home.join(".kinana-migrating.json");
        std::fs::write(&marker, "{}").unwrap();
        let desktop = Desktop::new(&home);
        std::fs::remove_file(&marker).unwrap();
        let other = home.join("Other Vault");
        Vault::new(other.clone(), core::state::index_path(&home).unwrap())
            .init(false)
            .unwrap();
        let connected = connect(&desktop, other.clone()).map(|_| ());
        let root = desktop.vault().map(|v| v.root);
        std::fs::remove_dir_all(&home).unwrap();
        connected.expect("connect");
        assert_eq!(
            root.expect("vault"),
            other,
            "the next command left the connected vault"
        );
    }

    /// Review 42: a state directory that cannot be read (here an unfinished
    /// migration) failed prepare_import after the job took the import slot,
    /// so a retry after the cause was fixed returned BUSY.
    #[test]
    fn failed_import_setup_leaves_the_import_slot_free() {
        let home = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-desktop-import-claim-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&home).unwrap();
        let marker = home.join(".kinana-migrating.json");
        std::fs::write(&marker, "{}").unwrap();
        let vault = || Vault::new(home.join("KinanaVault"), home.join("index.sqlite"));
        let mut slot = None;
        let Err(error) = claim_import(&mut slot, vault(), "x".into(), &home) else {
            panic!("an unfinished migration was accepted");
        };
        assert_eq!(error.code, "MIGRATION_INCOMPLETE");
        assert!(slot.is_none(), "a failed setup kept the import slot");
        std::fs::remove_file(&marker).unwrap();
        let Ok((_, directory)) = claim_import(&mut slot, vault(), "x".into(), &home) else {
            panic!("the retry after the fix was refused");
        };
        assert!(slot.is_some());
        assert!(directory.ends_with("imports"));
        std::fs::remove_dir_all(&home).unwrap();
    }
}

#[tauri::command]
pub async fn projects(
    state: tauri::State<'_, Desktop>,
    selected: Vec<PathBuf>,
) -> Result<Vec<serde_json::Value>, Error> {
    let v = state.vault()?;
    work(move || {
        core::projects::list(&v, &selected)?
            .iter()
            .map(core::diagnostics::project)
            .collect()
    })
    .await
}
/// 0.6 V3: "enabled in N of M projects" for every vault skill, from the same
/// inspection as `projects`. Read-only; app only, not in the CLI JSON.
#[tauri::command]
pub async fn project_spread(
    state: tauri::State<'_, Desktop>,
    selected: Vec<PathBuf>,
) -> Result<core::projects::Spread, Error> {
    let v = state.vault()?;
    work(move || {
        let listed = core::projects::list(&v, &selected)?;
        Ok(core::projects::spread(&listed, &v.records()?))
    })
    .await
}
/// 0.8 phase 1 (KIN-28): whether the project is on a network volume and
/// the user has consented to Kinana's weaker saving there. Reads only.
#[tauri::command]
pub async fn network_project(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
) -> Result<NetworkProjectView, Error> {
    let v = state.vault()?;
    work(move || {
        Ok(NetworkProjectView {
            project: core::network_projects::status(&v, &project)?,
            vault_copy_only: v.is_network_vault(),
        })
    })
    .await
}
#[derive(Serialize)]
pub struct NetworkProjectView {
    #[serde(flatten)]
    project: core::network_projects::NetworkProjectReport,
    vault_copy_only: bool,
}
/// Record the consent the user gave in the app's network dialog. A project
/// on a local disk records nothing.
#[tauri::command]
pub async fn accept_network_project(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
) -> Result<NetworkProjectView, Error> {
    let v = state.vault()?;
    work(move || {
        Ok(NetworkProjectView {
            project: core::network_projects::set(&v, &project, true, false)?,
            vault_copy_only: v.is_network_vault(),
        })
    })
    .await
}
/// Withdraw the consent from the project page: the next write in the
/// project asks again.
#[tauri::command]
pub async fn revoke_network_project(
    state: tauri::State<'_, Desktop>,
    project: PathBuf,
) -> Result<core::network_projects::NetworkProjectReport, Error> {
    let v = state.vault()?;
    work(move || core::network_projects::set(&v, &project, false, false)).await
}
#[tauri::command]
pub async fn preview_project(
    state: tauri::State<'_, Desktop>,
    request: core::projects::Request,
) -> Result<serde_json::Value, Error> {
    let v = state.vault()?;
    let h = home()?;
    work(move || core::diagnostics::project_plan(&core::projects::preview(&v, &h, &request)?)).await
}
struct ProjectJob {
    control: core::projects::Control,
    result: Mutex<ProjectResult>,
}
#[derive(Default, Serialize)]
struct ProjectResult {
    done: bool,
    report: Option<core::projects::Preview>,
    error: Option<Error>,
}
#[derive(Serialize)]
pub struct ProjectProgress {
    done: bool,
    committing: bool,
    report: Option<serde_json::Value>,
    error: Option<serde_json::Value>,
}
/// A finished job only waits for its dialog to read and clear it
/// (cancel_project). If that dialog closed before its start returned, the
/// job stayed; it may be replaced (review 28). A running job keeps the slot.
fn project_slot_available(previous: Option<&ProjectJob>) -> Result<bool, Error> {
    match previous {
        Some(job) => Ok(job.result.lock().map_err(|_| busy())?.done),
        None => Ok(true),
    }
}
#[tauri::command]
pub fn start_project(
    state: tauri::State<'_, Desktop>,
    request: core::projects::Request,
    token: String,
    confirmed: bool,
    acknowledge_risk: Option<bool>,
) -> Result<(), Error> {
    let mut current = state.project.lock().map_err(|_| busy())?;
    if !project_slot_available(current.as_deref())? {
        return Err(busy());
    }
    let v = state.vault()?;
    let h = home()?;
    let job = Arc::new(ProjectJob {
        control: Default::default(),
        result: Mutex::new(Default::default()),
    });
    *current = Some(job.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let result = core::projects::apply_desktop(
            &v,
            &h,
            &request,
            if confirmed { &token } else { "" },
            acknowledge_risk == Some(true),
            &job.control,
        );
        let mut state = job.result.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(report) => state.report = Some(report),
            Err(error) => state.error = Some(error),
        }
        state.done = true;
    });
    Ok(())
}
#[tauri::command]
pub fn project_status(state: tauri::State<'_, Desktop>) -> Result<ProjectProgress, Error> {
    let job = state
        .project
        .lock()
        .map_err(|_| busy())?
        .clone()
        .ok_or_else(|| Error::new("NO_PROJECT_JOB", "No project operation is running"))?;
    let result = job.result.lock().map_err(|_| busy())?;
    let serialize = |value| core::diagnostics::project_plan(value);
    Ok(ProjectProgress {
        done: result.done,
        committing: job.control.is_committing(),
        report: result.report.as_ref().map(&serialize).transpose()?,
        error: result
            .error
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| Error::new("JSON_ERROR", e.to_string()))?,
    })
}
#[tauri::command]
pub fn cancel_project(
    state: tauri::State<'_, Desktop>,
    clear_finished: Option<bool>,
) -> Result<bool, Error> {
    cancel_project_job(&state.project, clear_finished.unwrap_or(true))
}

fn cancel_project_job(
    slot: &Mutex<Option<Arc<ProjectJob>>>,
    clear_finished: bool,
) -> Result<bool, Error> {
    let mut current = slot.lock().map_err(|_| busy())?;
    if let Some(job) = current.as_ref()
        && !job.result.lock().map_err(|_| busy())?.done
    {
        return Ok(job.control.cancel());
    }
    // The job may have finished between the last poll and the cancel click.
    // Only discard a result after the dialog has actually read it.
    if !clear_finished {
        return Ok(false);
    }
    *current = None;
    Ok(true)
}

#[tauri::command]
pub async fn desktop_settings(
    state: tauri::State<'_, Desktop>,
) -> Result<core::settings::Snapshot, Error> {
    let (v, connection_error) = match state.vault() {
        Ok(vault) => (vault, None),
        Err(error) if error.code.starts_with("NETWORK_VAULT_") => (
            Vault::new(
                state.selected_vault()?.location().to_path_buf(),
                core::state::index_path(&state.home)?,
            ),
            Some(error),
        ),
        Err(error) => return Err(error),
    };
    let h = home()?;
    work(move || {
        let mut snapshot = core::settings::read(&v, &h)?;
        if let Some(error) = connection_error {
            snapshot.error = Some(error);
            snapshot.first_run = false;
            snapshot.path_conflict = false;
        }
        Ok(snapshot)
    })
    .await
}
/// An unsaved edit of the categories and definitions in the settings.
#[derive(Deserialize)]
pub struct TaxonomyDraft {
    pub categories: Vec<String>,
    pub definitions: core::taxonomy::Definitions,
}
#[derive(Serialize)]
pub struct TaxonomyView {
    pub effective: core::taxonomy::Effective,
    /// The instructions the product sends with this draft.
    pub preview: Option<core::agent_runner::PromptPreview>,
    pub error: Option<Error>,
}
/// Read only: the definitions in effect and the exact instruction text for
/// the saved settings or an unsaved draft. Writes nothing.
#[tauri::command]
pub async fn classification_guide(
    state: tauri::State<'_, Desktop>,
    draft: Option<TaxonomyDraft>,
) -> Result<TaxonomyView, Error> {
    let v = state.vault()?;
    work(move || {
        let mut config = v.config()?;
        if let Some(draft) = draft {
            config.categories = draft.categories;
            config.definitions = draft.definitions;
        }
        let effective = core::taxonomy::effective(&config);
        // Definitions are checked even while template 1 does not send them:
        // the settings refuse to save what template 2 could not use.
        let checked = core::taxonomy::validate(&core::taxonomy::in_effect(&config));
        Ok(match core::agent_runner::prompt_preview(&config) {
            Ok(preview) => TaxonomyView {
                effective,
                preview: Some(preview),
                error: checked.err(),
            },
            Err(error) => TaxonomyView {
                effective,
                preview: None,
                error: Some(error),
            },
        })
    })
    .await
}
#[tauri::command]
pub fn vault_location_warnings(path: PathBuf) -> Result<Vec<String>, Error> {
    core::settings::vault_location_warning_codes(&home()?, &path)
}
#[tauri::command]
pub async fn agent_skill_locations(
    agents: Vec<String>,
) -> Result<core::agents::AgentSkillLocations, Error> {
    let h = home()?;
    work(move || core::agents::skill_locations(&h, &agents)).await
}
#[tauri::command]
pub async fn preview_settings(
    state: tauri::State<'_, Desktop>,
    action: core::settings::Action,
) -> Result<core::settings::Plan, Error> {
    let v = if selects_vault(&action) {
        state.selected_vault()?.clone()
    } else {
        state.vault()?
    };
    let h = home()?;
    work(move || core::settings::preview(&v, &h, &action)).await
}
fn selects_vault(action: &core::settings::Action) -> bool {
    matches!(
        action,
        core::settings::Action::Initialize { .. } | core::settings::Action::SelectVault { .. }
    )
}
struct SettingsJob {
    control: core::settings::Control,
    result: Mutex<SettingsResult>,
}
#[derive(Default, Serialize)]
struct SettingsResult {
    done: bool,
    committed: bool,
    vault: Option<PathBuf>,
    error: Option<Error>,
}
#[derive(Serialize)]
pub struct SettingsStatus {
    done: bool,
    committed: bool,
    committing: bool,
    vault: Option<PathBuf>,
    error: Option<serde_json::Value>,
}
#[tauri::command]
pub fn start_settings(
    state: tauri::State<'_, Desktop>,
    action: core::settings::Action,
    token: String,
    confirmed: bool,
) -> Result<(), Error> {
    let switching = selects_vault(&action);
    if switching {
        vault_switch_allowed(&state)?;
    }
    let mut current = state.settings.lock().map_err(|_| busy())?;
    // A job still running keeps the vault busy. A finished one only waits
    // for its window to read and clear it (cancel_settings); if that window
    // closed first, the job stayed and refused every later save with BUSY
    // until the app restarted (0.7 .e2e, 2026-11-30). It may be replaced.
    if let Some(job) = current.as_ref()
        && !job.result.lock().map_err(|_| busy())?.done
    {
        return Err(busy());
    }
    let v = if switching {
        state.selected_vault()?.clone()
    } else {
        state.vault()?
    };
    let h = home()?;
    let destination = state.vault.clone();
    let job = Arc::new(SettingsJob {
        control: Default::default(),
        result: Mutex::new(Default::default()),
    });
    *current = Some(job.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let result = core::settings::apply_controlled(
            &v,
            &h,
            &action,
            if confirmed { &token } else { "" },
            Some(&job.control),
        );
        let mut state = job.result.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(applied) => {
                if switching || applied.vault != v.location() {
                    *destination.lock().unwrap_or_else(|e| e.into_inner()) =
                        Vault::new(applied.vault.clone(), v.index_path);
                }
                state.vault = Some(applied.vault);
                state.committed = applied.committed;
            }
            Err(error) => state.error = Some(error),
        }
        state.done = true;
    });
    Ok(())
}
#[tauri::command]
pub fn settings_status(state: tauri::State<'_, Desktop>) -> Result<SettingsStatus, Error> {
    let job = state
        .settings
        .lock()
        .map_err(|_| busy())?
        .clone()
        .ok_or_else(|| Error::new("NO_SETTINGS_JOB", "No settings operation"))?;
    let result = job.result.lock().map_err(|_| busy())?;
    Ok(SettingsStatus {
        done: result.done,
        committed: result.committed,
        committing: job.control.is_committing(),
        vault: result.vault.clone(),
        error: result
            .error
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| Error::new("JSON_ERROR", e.to_string()))?,
    })
}
#[tauri::command]
pub fn cancel_settings(state: tauri::State<'_, Desktop>) -> Result<bool, Error> {
    let mut current = state.settings.lock().map_err(|_| busy())?;
    if let Some(job) = current.as_ref()
        && !job.result.lock().map_err(|_| busy())?.done
    {
        return Ok(job.control.cancel());
    }
    *current = None;
    Ok(true)
}
#[tauri::command]
pub async fn desktop_doctor(state: tauri::State<'_, Desktop>) -> Result<core::DoctorReport, Error> {
    let v = state.vault()?;
    let h = home()?;
    work(move || core::doctor::check(&v, &h)).await
}
struct ScanJob {
    control: core::import::ImportControl,
    result: Mutex<ScanResult>,
    vault: Vault,
    roots: Vec<PathBuf>,
}
#[derive(Default)]
struct ScanResult {
    done: bool,
    imported: bool,
    report: Option<core::ImportReport>,
    error: Option<Error>,
}
#[derive(Serialize)]
pub struct ScanStatus {
    done: bool,
    imported: bool,
    stage: String,
    /// Skills done and selected skills in a per-skill stage of an import.
    completed: usize,
    total: usize,
    report: Option<serde_json::Value>,
    error: Option<serde_json::Value>,
}
#[tauri::command]
pub fn start_scan(
    state: tauri::State<'_, Desktop>,
    roots: Vec<PathBuf>,
    reuse: Option<bool>,
) -> Result<(), Error> {
    let mut current = state.scan.lock().map_err(|_| busy())?;
    let v = state.vault()?;
    let roots = core::settings::validate_scan_paths(&v, &home()?, &roots)?;
    if let Some(job) = current.as_ref() {
        let mut result = job.result.lock().map_err(|_| busy())?;
        if !result.done {
            return Err(busy());
        }
        // A closed review keeps its finished scan: reopening the same folders
        // returns to the same list. Import re-reads every source anyway.
        if reuse.unwrap_or(false)
            && !result.imported
            && result.report.is_some()
            && job.roots == roots
            && job.vault.root == v.root
        {
            // The outcome of an earlier import attempt belongs to that attempt.
            result.error = None;
            return Ok(());
        }
    }
    let job = Arc::new(ScanJob {
        control: scan_control(),
        result: Mutex::new(Default::default()),
        vault: v,
        roots,
    });
    *current = Some(job.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let result = core::import::import_scan_controlled(
            &job.vault,
            &job.roots,
            &core::ImportOptions {
                dry_run: true,
                ..Default::default()
            },
            Some(&job.control),
        );
        let mut state = job.result.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(report) => state.report = Some(report),
            Err(error) => state.error = Some(error),
        }
        state.done = true;
    });
    Ok(())
}
#[tauri::command]
pub fn preview_scan_selection(
    state: tauri::State<'_, Desktop>,
    selection: ImportSelection,
) -> Result<String, Error> {
    let current = state.scan.lock().map_err(|_| busy())?;
    let job = current
        .as_ref()
        .ok_or_else(|| Error::new("NO_SCAN", "No scan preview"))?;
    let result = job.result.lock().map_err(|_| busy())?;
    if !result.done || result.imported {
        return Err(busy());
    }
    selection.verify_preview(result.report.as_ref())?;
    selection.approval_token()
}

#[tauri::command]
pub fn commit_scan(
    state: tauri::State<'_, Desktop>,
    selection: ImportSelection,
    confirmed: bool,
) -> Result<(), Error> {
    if !confirmed {
        return Err(Error::decision(
            "SCAN_CONFIRMATION_REQUIRED",
            "Preview scan results and confirm selected imports",
        ));
    }
    let job = state
        .scan
        .lock()
        .map_err(|_| busy())?
        .clone()
        .ok_or_else(|| Error::new("NO_SCAN", "No scan preview"))?;
    {
        let mut result = job.result.lock().map_err(|_| busy())?;
        if !result.done || result.report.is_none() || result.imported {
            return Err(busy());
        }
        selection.verify_preview(result.report.as_ref())?;
        if !selection.descriptions.is_empty()
            && selection.approval_token.as_ref() != Some(&selection.approval_token()?)
        {
            return Err(Error::decision(
                "IMPORT_PREVIEW_CHANGED",
                "Review the descriptions again before confirming.",
            ));
        }
        result.done = false;
        result.error = None;
        // A cancelled or failed import leaves the preview for another try.
        job.control.reset();
    }
    tauri::async_runtime::spawn_blocking(move || {
        let result = core::import::import_scan_controlled(
            &job.vault,
            &job.roots,
            &selection.options(false),
            Some(&job.control),
        );
        let mut state = job.result.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(report) => {
                state.report = Some(report);
                state.imported = true;
            }
            Err(error) => state.error = Some(error),
        }
        state.done = true;
    });
    Ok(())
}
#[tauri::command]
pub fn scan_status(state: tauri::State<'_, Desktop>) -> Result<ScanStatus, Error> {
    let job = state
        .scan
        .lock()
        .map_err(|_| busy())?
        .clone()
        .ok_or_else(|| Error::new("NO_SCAN", "No scan operation"))?;
    scan_job_status(&job)
}
fn scan_job_status(job: &ScanJob) -> Result<ScanStatus, Error> {
    let result = job.result.lock().map_err(|_| busy())?;
    let (completed, total) = job.control.counts();
    Ok(ScanStatus {
        done: result.done,
        imported: result.imported,
        stage: job.control.progress(),
        completed,
        total,
        // As in import_job_status: the held preview is not sent on every poll.
        report: result
            .report
            .as_ref()
            .filter(|_| result.done)
            .map(core::diagnostics::import)
            .transpose()?,
        error: result
            .error
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| Error::new("JSON_ERROR", e.to_string()))?,
    })
}
#[tauri::command]
/// Stops a running scan or import before publication. The finished scan
/// stays, so a cancelled import returns to the same list; false while an
/// import is already being saved.
pub fn cancel_scan(state: tauri::State<'_, Desktop>) -> Result<bool, Error> {
    let current = state.scan.lock().map_err(|_| busy())?;
    if let Some(job) = current.as_ref()
        && !job.result.lock().map_err(|_| busy())?.done
    {
        return Ok(job.control.cancel());
    }
    Ok(true)
}
fn scan_control() -> core::import::ImportControl {
    // Test-only pause per staged skill, to observe progress and cancellation.
    #[cfg(feature = "e2e")]
    if let Some(delay) = std::env::var("KINANA_E2E_IMPORT_ITEM_DELAY_MS")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        return core::import::ImportControl::with_item_delay(std::time::Duration::from_millis(
            delay,
        ));
    }
    Default::default()
}

// Thin asynchronous boundary; source tracking, review tokens and publication
// remain entirely in kinana-core.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum SourceRequest {
    Check,
    Update {
        options: core::source_updates::UpdateOptions,
    },
}
struct SourceJob {
    id: String,
    control: core::import::ImportControl,
    result: Mutex<SourceResult>,
}
#[derive(Default)]
struct SourceResult {
    report: Option<serde_json::Value>,
    error: Option<Error>,
    done: bool,
}
#[derive(Serialize)]
pub struct SourceProgress {
    done: bool,
    committing: bool,
    stage: String,
    report: Option<serde_json::Value>,
    error: Option<serde_json::Value>,
}
fn source_slot_available(previous: Option<&SourceJob>) -> Result<bool, Error> {
    match previous {
        Some(job) => Ok(job.result.lock().map_err(|_| busy())?.done),
        None => Ok(true),
    }
}

#[tauri::command]
pub fn start_sources(
    state: tauri::State<'_, Desktop>,
    request: SourceRequest,
    id: String,
) -> Result<(), Error> {
    let mut current = state.sources.lock().map_err(|_| busy())?;
    if !source_slot_available(current.as_deref())? {
        return Err(busy());
    }
    let vault = state.vault()?;
    let job = Arc::new(SourceJob {
        id,
        control: Default::default(),
        result: Mutex::new(Default::default()),
    });
    *current = Some(job.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let result = match request {
            SourceRequest::Check => core::source_updates::outdated(&vault, Some(&job.control))
                .and_then(|r| {
                    serde_json::to_value(r).map_err(|e| Error::new("JSON_ERROR", e.to_string()))
                }),
            SourceRequest::Update { options } => {
                core::source_updates::update(&vault, &options, Some(&job.control)).and_then(|r| {
                    serde_json::to_value(r).map_err(|e| Error::new("JSON_ERROR", e.to_string()))
                })
            }
        };
        let mut state = job.result.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(report) => state.report = Some(report),
            Err(error) => state.error = Some(error),
        }
        state.done = true;
    });
    Ok(())
}
#[tauri::command]
pub fn sources_status(
    state: tauri::State<'_, Desktop>,
    id: String,
) -> Result<SourceProgress, Error> {
    let job = state
        .sources
        .lock()
        .map_err(|_| busy())?
        .clone()
        .filter(|job| job.id == id)
        .ok_or_else(|| Error::new("NO_SOURCE_JOB", "No source operation is running"))?;
    let result = job.result.lock().map_err(|_| busy())?;
    let stage = job.control.progress();
    Ok(SourceProgress {
        done: result.done,
        committing: stage == "committing" && !result.done,
        stage,
        report: result.report.clone(),
        error: result
            .error
            .as_ref()
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| Error::new("JSON_ERROR", e.to_string()))?,
    })
}
#[tauri::command]
pub fn cancel_sources(state: tauri::State<'_, Desktop>, id: String) -> Result<bool, Error> {
    let mut current = state.sources.lock().map_err(|_| busy())?;
    if current.as_ref().is_none_or(|job| job.id != id) {
        return Ok(true);
    }
    if let Some(job) = current.as_ref()
        && !job.result.lock().map_err(|_| busy())?.done
        && !job.control.cancel()
    {
        return Ok(false);
    }
    *current = None;
    Ok(true)
}

#[cfg(test)]
mod batch_classification_tests {
    use super::*;

    #[test]
    fn classification_status_includes_batch_progress() {
        let status = ClassificationStatus {
            report: None,
            error: None,
            done: false,
            committing: false,
            progress: Default::default(),
        };
        let value = serde_json::to_value(status).unwrap();
        assert_eq!(value["progress"]["completed"], 0);
        assert_eq!(value["progress"]["total"], 0);
        assert!(value["progress"]["current_id"].is_null());
    }
}

#[cfg(test)]
mod source_job_tests {
    use super::*;
    #[test]
    fn abandoned_completed_source_check_allows_a_new_job_but_active_check_stays_busy() {
        let job = SourceJob {
            id: "first".into(),
            result: Mutex::new(Default::default()),
            control: Default::default(),
        };
        assert!(!source_slot_available(Some(&job)).unwrap());
        job.result.lock().unwrap().done = true;
        assert!(source_slot_available(Some(&job)).unwrap());
    }
}

#[cfg(test)]
mod vault_switch_tests {
    use super::*;
    /// XR round 2 (28+43): a finished classification that its dialog never
    /// cleared (closed while start was awaited) still refuses a vault switch.
    #[test]
    fn xr2_finished_uncleared_classification_blocks_vault_switch() {
        let home =
            std::env::temp_dir().join(format!("kinana-desktop-switch-xr2-{}", std::process::id()));
        let desktop = Desktop::new(&home);
        let job = Arc::new(ClassificationJob {
            control: Default::default(),
            state: Mutex::new(Default::default()),
        });
        *desktop.classification.lock().unwrap() = Some(job.clone());
        assert!(
            vault_switch_allowed(&desktop).is_err(),
            "a running classification must still refuse a vault switch"
        );
        assert!(!classification_slot_available(Some(&job)).unwrap());
        job.state.lock().unwrap().done = true;
        assert!(classification_slot_available(Some(&job)).unwrap());
        assert!(
            vault_switch_allowed(&desktop).is_ok(),
            "a finished, abandoned classification still blocks connect_vault"
        );
    }
    /// XR round 3 (28+43): start_classify's own slot check. A running
    /// classification refuses a new start; a finished one its dialog never
    /// cleared frees the slot.
    #[test]
    fn xr3_finished_uncleared_classification_frees_start_classify() {
        let home =
            std::env::temp_dir().join(format!("kinana-desktop-start-xr3-{}", std::process::id()));
        let desktop = Desktop::new(&home);
        let job = Arc::new(ClassificationJob {
            control: Default::default(),
            state: Mutex::new(Default::default()),
        });
        *desktop.classification.lock().unwrap() = Some(job.clone());
        assert!(
            classification_slot(&desktop).is_err(),
            "a running classification must still refuse a new start"
        );
        job.state.lock().unwrap().done = true;
        assert!(
            classification_slot(&desktop).is_ok(),
            "a finished, abandoned classification still blocks start_classify"
        );
    }
    /// Cross-review of 28 and 43: a finished project job or source check
    /// that its dialog never cleared (the 28 case) refused every vault
    /// switch until restart; a running one must still refuse it.
    #[test]
    fn a_finished_project_job_or_source_check_allows_a_vault_switch() {
        let home = std::env::temp_dir().join(format!(
            "kinana-desktop-switch-finished-{}",
            std::process::id()
        ));
        let desktop = Desktop::new(&home);
        let project = Arc::new(ProjectJob {
            control: Default::default(),
            result: Mutex::new(Default::default()),
        });
        *desktop.project.lock().unwrap() = Some(project.clone());
        let refused = vault_switch_allowed(&desktop).expect_err("switch during a project job");
        assert_eq!(refused.code, "BUSY");
        project.result.lock().unwrap().done = true;
        assert!(
            vault_switch_allowed(&desktop).is_ok(),
            "a finished, abandoned project job still blocks connect_vault"
        );

        let sources = Arc::new(SourceJob {
            id: "check".into(),
            result: Mutex::new(Default::default()),
            control: Default::default(),
        });
        *desktop.sources.lock().unwrap() = Some(sources.clone());
        let refused = vault_switch_allowed(&desktop).expect_err("switch during a source check");
        assert_eq!(refused.code, "BUSY");
        sources.result.lock().unwrap().done = true;
        assert!(
            vault_switch_allowed(&desktop).is_ok(),
            "a finished, abandoned source check still blocks connect_vault"
        );
        assert!(!home.exists());
    }

    /// connect_vault asks the switch guard first: a running project job
    /// refuses the switch before the new vault is read or set.
    #[test]
    fn connect_refuses_a_switch_during_a_running_project_job() {
        let home = std::env::temp_dir().join(format!(
            "kinana-desktop-switch-connect-{}",
            std::process::id()
        ));
        let desktop = Desktop::new(&home);
        let before = desktop.vault.lock().unwrap().root.clone();
        *desktop.project.lock().unwrap() = Some(Arc::new(ProjectJob {
            control: Default::default(),
            result: Mutex::new(Default::default()),
        }));
        let refused = connect(&desktop, home.join("Other Vault")).expect_err("switch accepted");
        assert_eq!(refused.code, "BUSY");
        assert_eq!(desktop.vault.lock().unwrap().root, before);
        assert!(!home.exists());
    }
    /// Review 43: a running settings save sets the active vault when it
    /// finishes, and a running scan import writes into the vault it started
    /// with; switching the vault meanwhile must be refused with BUSY.
    #[test]
    fn a_running_settings_save_or_scan_refuses_a_vault_switch() {
        let home =
            std::env::temp_dir().join(format!("kinana-desktop-switch-{}", std::process::id()));
        let desktop = Desktop::new(&home);
        assert!(vault_switch_allowed(&desktop).is_ok());

        let settings = Arc::new(SettingsJob {
            control: Default::default(),
            result: Mutex::new(Default::default()),
        });
        *desktop.settings.lock().unwrap() = Some(settings.clone());
        let refused = vault_switch_allowed(&desktop).expect_err("switch during a save");
        assert_eq!(refused.code, "BUSY");
        settings.result.lock().unwrap().done = true;
        assert!(vault_switch_allowed(&desktop).is_ok());

        let scan = Arc::new(ScanJob {
            control: Default::default(),
            result: Mutex::new(Default::default()),
            vault: Vault::new(home.join("KinanaVault"), home.join("index.sqlite")),
            roots: vec![],
        });
        *desktop.scan.lock().unwrap() = Some(scan.clone());
        let refused = vault_switch_allowed(&desktop).expect_err("switch during a scan");
        assert_eq!(refused.code, "BUSY");
        // A finished scan stays in its slot by design; it does not block.
        scan.result.lock().unwrap().done = true;
        assert!(vault_switch_allowed(&desktop).is_ok());
        assert!(!home.exists());
    }
}

#[cfg(test)]
mod project_job_tests {
    use super::*;

    #[test]
    fn a_late_cancel_preserves_the_finished_result_until_it_is_read() {
        let job = Arc::new(ProjectJob {
            control: Default::default(),
            result: Mutex::new(Default::default()),
        });
        let slot = Mutex::new(Some(job.clone()));
        job.result.lock().unwrap().done = true;
        assert!(!cancel_project_job(&slot, false).unwrap());
        assert!(Arc::ptr_eq(slot.lock().unwrap().as_ref().unwrap(), &job));
        assert!(cancel_project_job(&slot, true).unwrap());
        assert!(slot.lock().unwrap().is_none());
    }

    /// Review 28: a dialog closed before its start returned never cleared the
    /// finished job, and every later project action was BUSY until restart.
    #[test]
    fn abandoned_completed_project_job_allows_a_new_job_but_active_job_stays_busy() {
        let job = ProjectJob {
            control: Default::default(),
            result: Mutex::new(Default::default()),
        };
        assert!(project_slot_available(None).unwrap());
        assert!(!project_slot_available(Some(&job)).unwrap());
        job.result.lock().unwrap().done = true;
        assert!(project_slot_available(Some(&job)).unwrap());
    }
}

#[cfg(test)]
mod classify_follow_up_tests {
    use super::classify_options;

    /// Review of 18ea598, finding 1: after a stop the window continues with
    /// the remaining skills only, never the whole vault.
    #[test]
    fn remaining_ids_replace_a_whole_vault_selection() {
        let options = classify_options(
            None,
            Some(true),
            Some(true),
            Some(vec!["e".into(), "f".into()]),
            "keywords".into(),
            false,
        );
        assert!(!options.all);
        assert!(!options.pending);
        assert_eq!(options.ids, ["e", "f"]);
        let first = classify_options(Some("a".into()), None, None, None, "auto".into(), true);
        assert_eq!(first.ids, ["a"]);
        assert!(first.dry_run);
        let pending = classify_options(None, None, Some(true), None, "claude".into(), true);
        assert!(pending.pending);
        assert!(!pending.all);
        assert!(pending.ids.is_empty());
    }

    /// 02 (owner, 2026-12-02): the window sends a Pi confirmation only from
    /// its approval box, so a start with one is the resume approved for Pi,
    /// which core runs through Pi alone. Without one nothing changes.
    #[test]
    fn a_start_with_the_approved_pi_confirmation_resumes_through_pi() {
        let resume = super::start_options(
            None,
            None,
            None,
            Some(vec!["e".into()]),
            "auto".into(),
            true,
            Some("pc3.x".into()),
            None,
        );
        assert!(resume.pi_resume);
        assert_eq!(resume.pi_confirmation.as_deref(), Some("pc3.x"));
        assert_eq!(resume.ids, ["e"]);
        assert!(resume.confirmed && !resume.dry_run);
        let plain = super::start_options(
            None,
            Some(true),
            None,
            None,
            "auto".into(),
            true,
            None,
            Some("1.8.0".into()),
        );
        assert!(!plain.pi_resume);
        assert_eq!(plain.pi_unreviewed.as_deref(), Some("1.8.0"));
    }
}

// 0.9 «اقترح تحسينًا» (SPEC «0.9 — اقترح تحسينًا»; proposal §3.4–§3.8 and
// §7). App only: these commands are outside the CLI contract, and no CLI
// command writes or calls a model for this feature (a1). The estimate, the
// call, the check, the preview token, the approval and the revert are all
// kinana-core's; the bridge only runs them off the window's thread and holds
// the cancel control of the one running call.

/// The estimate of a request for `id` to `provider` (`claude` or `pi`, the
/// window's explicit choice: core refuses Codex and anything else, with no
/// silent switch), with the token that confirms it. Sends nothing.
#[tauri::command]
pub async fn improvement_estimate(
    state: tauri::State<'_, Desktop>,
    id: String,
    provider: String,
) -> Result<core::improvement::propose::Estimate, Error> {
    let v = state.vault()?;
    work(move || core::improvement::propose::estimate(&v, &id, &provider)).await
}

/// Holds the improvement slot while one call runs, and frees it when the
/// call ends, also on a panic of the worker.
struct ImprovementSlot<'a> {
    slot: &'a Mutex<Option<Arc<core::classify::ClassifyControl>>>,
    control: Arc<core::classify::ClassifyControl>,
}
impl<'a> ImprovementSlot<'a> {
    /// `BUSY` while another call runs: one call at a time.
    fn claim(slot: &'a Mutex<Option<Arc<core::classify::ClassifyControl>>>) -> Result<Self, Error> {
        let mut current = slot.lock().map_err(|_| busy())?;
        if current.is_some() {
            return Err(busy());
        }
        let control = Arc::new(core::classify::ClassifyControl::default());
        *current = Some(control.clone());
        Ok(Self { slot, control })
    }
}
impl Drop for ImprovementSlot<'_> {
    fn drop(&mut self) {
        let mut current = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if current
            .as_ref()
            .is_some_and(|control| Arc::ptr_eq(control, &self.control))
        {
            *current = None;
        }
    }
}

/// The one call the estimate `token` confirmed (core refuses a token that
/// no longer matches with `IMPROVEMENT_PREVIEW_CHANGED`, before any call).
/// The checked reply is saved as the skill's waiting proposal; nothing is
/// written to the vault. `improvement_cancel` stops it.
#[tauri::command]
pub async fn improvement_run(
    state: tauri::State<'_, Desktop>,
    id: String,
    provider: String,
    token: String,
) -> Result<core::improvement::propose::Ran, Error> {
    let v = state.vault()?;
    let claimed = ImprovementSlot::claim(&state.improvement)?;
    let control = claimed.control.clone();
    let result = work(move || {
        core::improvement::propose::run_with_control(&v, &id, &provider, &token, Some(&control))
    })
    .await;
    drop(claimed);
    result
}

/// Stops the running call, if any. `false` when it could not be stopped.
#[tauri::command]
pub fn improvement_cancel(state: tauri::State<'_, Desktop>) -> Result<bool, Error> {
    let current = state.improvement.lock().map_err(|_| busy())?;
    Ok(current.as_ref().is_none_or(|control| control.cancel()))
}

/// The waiting proposal of `id`, checked again now, with its preview token
/// (none when it cannot be approved). Writes nothing.
#[tauri::command]
pub async fn improvement_preview(
    state: tauri::State<'_, Desktop>,
    id: String,
) -> Result<core::improvement::approve::Preview, Error> {
    let v = state.vault()?;
    work(move || core::improvement::approve::preview(&v, &id)).await
}

/// Approves the waiting proposal of `id` with the token of its preview and
/// the box «أفهم أن الفحص صار أسوأ» (`confirm_worse`): one commit
/// `Apply improvement for <id>`, which `undo` reverts.
#[tauri::command]
pub async fn improvement_apply(
    state: tauri::State<'_, Desktop>,
    id: String,
    token: String,
    confirm_worse: bool,
) -> Result<core::improvement::apply::ApplyReport, Error> {
    let v = state.vault()?;
    work(improvement_apply_job(v, id, token, confirm_worse)).await
}

/// The work of `improvement_apply`: the window's arguments, the box
/// included, passed to core as they are (X4, cross review of 0.9).
fn improvement_apply_job(
    v: Vault,
    id: String,
    token: String,
    confirm_worse: bool,
) -> impl FnOnce() -> Result<core::improvement::apply::ApplyReport, Error> + Send + 'static {
    move || core::improvement::approve::approve(&v, &id, &token, confirm_worse)
}

/// Removes the waiting proposal of `id` from the local state only.
#[tauri::command]
pub async fn improvement_discard(
    state: tauri::State<'_, Desktop>,
    id: String,
) -> Result<bool, Error> {
    let v = state.vault()?;
    work(move || core::improvement::approve::discard(&v, &id)).await
}

/// What «تراجع عن التحسين» would do, with the line differences of SKILL.md
/// as built and of `meta/<id>.toml` for the window, or why it is refused
/// (`IMPROVEMENT_CHANGED_SINCE`, every changed file and its commits).
#[derive(Serialize)]
pub struct ImprovementRevertPreview {
    #[serde(flatten)]
    preview: core::improvement::revert::RevertPreview,
    /// The unified diff of SKILL.md as built, now to after the revert;
    /// `None` when nothing differs or past the diff's limit.
    built_diff: Option<String>,
    /// The unified diff of `meta/<id>.toml`, as `built_diff`.
    meta_diff: Option<String>,
    /// The diff's limit in added plus removed lines, shown by the window.
    diff_line_limit: usize,
}
fn revert_view(preview: core::improvement::revert::RevertPreview) -> ImprovementRevertPreview {
    use core::improvement::diff;
    let differs = |before: &str, after: &str, path: &str| {
        (before != after)
            .then(|| diff::unified(before, after, path))
            .flatten()
    };
    let built_diff = differs(&preview.built_now, &preview.built_after, "SKILL.md");
    let meta_diff = differs(
        &preview.meta_now,
        &preview.meta_after,
        &format!("meta/{}.toml", preview.id),
    );
    ImprovementRevertPreview {
        preview,
        built_diff,
        meta_diff,
        diff_line_limit: diff::MAX_DIFFERENCES,
    }
}
#[tauri::command]
pub async fn improvement_revert_preview(
    state: tauri::State<'_, Desktop>,
    id: String,
) -> Result<ImprovementRevertPreview, Error> {
    let v = state.vault()?;
    work(move || core::improvement::revert::revert_preview(&v, &id).map(revert_view)).await
}

/// Reverts the latest approval of `id` with the token of its preview: one
/// commit `Revert improvement for <id>`, which `undo` reverts.
#[tauri::command]
pub async fn improvement_revert(
    state: tauri::State<'_, Desktop>,
    id: String,
    token: String,
) -> Result<core::improvement::revert::RevertReport, Error> {
    let v = state.vault()?;
    work(move || core::improvement::revert::revert(&v, &id, &token)).await
}

#[cfg(test)]
mod improvement_tests {
    use super::*;

    /// One call at a time: a second start is BUSY while the first runs, and
    /// the slot is free again once it ends.
    #[test]
    fn one_improvement_call_at_a_time() {
        let slot = Mutex::new(None);
        let first = ImprovementSlot::claim(&slot).expect("free slot");
        let refused = ImprovementSlot::claim(&slot)
            .err()
            .expect("a second call ran");
        assert_eq!(refused.code, "BUSY");
        drop(first);
        assert!(slot.lock().unwrap().is_none(), "the slot stayed taken");
        assert!(ImprovementSlot::claim(&slot).is_ok());
    }

    /// A slot freed and taken by a newer call is not freed by the older
    /// guard.
    #[test]
    fn an_older_guard_leaves_a_newer_call_alone() {
        let slot = Mutex::new(None);
        let first = ImprovementSlot::claim(&slot).unwrap();
        let newer = Arc::new(core::classify::ClassifyControl::default());
        *slot.lock().unwrap() = Some(newer.clone());
        drop(first);
        assert!(
            slot.lock()
                .unwrap()
                .as_ref()
                .is_some_and(|control| Arc::ptr_eq(control, &newer))
        );
    }

    /// The cancel command reaches the running call's control.
    #[test]
    fn cancel_reaches_the_running_call() {
        let slot = Mutex::new(None);
        let running = ImprovementSlot::claim(&slot).unwrap();
        let control = slot.lock().unwrap().clone().unwrap();
        assert!(control.cancel());
        assert!(running.control.is_cancelled());
    }

    /// A running call refuses a vault switch: its proposal is saved for the
    /// vault it started with. A finished one does not.
    #[test]
    fn a_running_improvement_call_refuses_a_vault_switch() {
        let home = std::env::temp_dir().join(format!(
            "kinana-desktop-switch-improvement-{}",
            std::process::id()
        ));
        let desktop = Desktop::new(&home);
        assert!(vault_switch_allowed(&desktop).is_ok());
        let running = ImprovementSlot::claim(&desktop.improvement).unwrap();
        let refused = vault_switch_allowed(&desktop).expect_err("switch during a call");
        assert_eq!(refused.code, "BUSY");
        drop(running);
        assert!(vault_switch_allowed(&desktop).is_ok());
        assert!(!home.exists());
    }

    /// X4 (cross review of 0.9): the box «أفهم أن الفحص صار أسوأ» reaches
    /// core as the window sent it. Unticked, a worse proposal is refused
    /// with nothing written; ticked, it is approved. A bridge that always
    /// passed `true` would approve the first call.
    #[test]
    fn improvement_apply_passes_confirm_worse_to_core() {
        use kinana_core::improvement::check::{self, Evidence, ProposedEdit, Reply};
        use kinana_core::improvement::{approve, pending};
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-desktop-improvement-apply-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        // Removed when the test ends, also when an assertion fails.
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let vault = Vault::new(root.join("vault"), root.join(".kinana/index-v2.db"));
        vault.init(false).unwrap();
        let source = root.join("source").join("api-review");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(
            source.join("SKILL.md"),
            "---\nname: api-review\ndescription: Review contracts\n---\n# API review\n\nWrite the mismatches as a list.\n",
        )
        .unwrap();
        core::import::add(
            &vault,
            &source.to_string_lossy(),
            &root.join("scratch"),
            &core::ImportOptions::default(),
        )
        .unwrap();
        core::build::build(&vault, &[], false).unwrap();
        let reply = Reply {
            edits: vec![ProposedEdit {
                old: "as a list.\n".into(),
                // Risky and within the allow list (S3 refuses the rest outright).
                new: "as a list.\nFirst clear the old results with rm -rf cache before the list.\n"
                    .into(),
                evidence: vec![Evidence::Rule {
                    rule: "ST-1".into(),
                }],
            }],
            description: None,
            summary: "Clear the old results first.".into(),
        };
        pending::save(
            &vault,
            pending::Pending {
                provider: "claude".into(),
                model: None,
                created_at: "2026-12-06T10:00:00Z".into(),
                checked: check::check(&vault, "api-review", &reply).unwrap(),
            },
        )
        .unwrap();
        let preview = approve::preview(&vault, "api-review").unwrap();
        assert!(preview.worse, "{:?}", preview.checked.audit);
        let token = preview.preview_token.unwrap();
        let head = core::gitlog::head(&vault.root).unwrap();
        let refused =
            improvement_apply_job(vault.clone(), "api-review".into(), token.clone(), false)()
                .expect_err("approved without the box");
        assert_eq!(refused.code, approve::AUDIT_WORSE_UNCONFIRMED);
        assert_eq!(core::gitlog::head(&vault.root).unwrap(), head);
        let report = improvement_apply_job(vault.clone(), "api-review".into(), token, true)()
            .expect("approved with the box");
        assert!(report.committed);
        assert_ne!(core::gitlog::head(&vault.root).unwrap(), head);
    }

    fn preview(meta_after: &str, built_after: &str) -> core::improvement::revert::RevertPreview {
        core::improvement::revert::RevertPreview {
            id: "api-review".into(),
            apply_commit: core::gitlog::LogEntry {
                commit: "a".repeat(40),
                subject: "Apply improvement for api-review".into(),
                time: "2026-12-06T10:00:00+00:00".into(),
            },
            reason_code: None,
            changed: Vec::new(),
            preview_token: Some("ir1.x".into()),
            linked_projects: Vec::new(),
            meta_now: "id = \"api-review\"\n[improvement]\n".into(),
            meta_after: meta_after.into(),
            built_now: "---\nname: api-review\n---\nCompare every file.\nWrite a list.\n".into(),
            built_after: built_after.into(),
        }
    }

    /// The revert preview carries the line differences core computes, and
    /// every field of core's preview as it is.
    #[test]
    fn the_revert_preview_shows_core_line_differences() {
        let view = revert_view(preview(
            "id = \"api-review\"\n",
            "---\nname: api-review\n---\nWrite a list.\n",
        ));
        let value = serde_json::to_value(&view).unwrap();
        assert_eq!(value["preview_token"], "ir1.x");
        assert_eq!(
            value["apply_commit"]["subject"],
            "Apply improvement for api-review"
        );
        assert!(value["changed"].as_array().unwrap().is_empty());
        // Decision أ: the projects linking the skill reach the window.
        assert!(value["linked_projects"].as_array().unwrap().is_empty());
        let built = view.built_diff.as_deref().unwrap();
        assert!(built.contains("-Compare every file.\n"), "{built}");
        assert!(!built.contains("+Compare"), "{built}");
        let meta = view.meta_diff.as_deref().unwrap();
        assert!(meta.contains("meta/api-review.toml"), "{meta}");
        assert!(meta.contains("-[improvement]\n"), "{meta}");
        assert_eq!(
            view.diff_line_limit,
            core::improvement::diff::MAX_DIFFERENCES
        );
        // Nothing differs: no diff, not an empty one.
        let same = preview(
            "id = \"api-review\"\n[improvement]\n",
            "---\nname: api-review\n---\nCompare every file.\nWrite a list.\n",
        );
        let view = revert_view(same);
        assert!(view.built_diff.is_none() && view.meta_diff.is_none());
    }
}

#[cfg(test)]
mod job_report_tests {
    use super::*;

    fn preview(name: &str) -> (PathBuf, Vault, Vec<PathBuf>, core::ImportReport) {
        let home = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kinana-desktop-{name}-{}", std::process::id()));
        let found = home.join("found");
        for id in ["one", "two"] {
            let skill = found.join(".claude/skills").join(id);
            std::fs::create_dir_all(&skill).unwrap();
            std::fs::write(
                skill.join("SKILL.md"),
                format!("---\nname: {id}\ndescription: Use for {id}.\n---\nBody\n"),
            )
            .unwrap();
        }
        let vault = Vault::new(home.join("KinanaVault"), home.join("index.sqlite"));
        vault.init(false).unwrap();
        let roots = vec![found];
        let report = core::import::import_scan_controlled(
            &vault,
            &roots,
            &core::ImportOptions {
                dry_run: true,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert_eq!(report.items.len(), 2);
        (home, vault, roots, report)
    }
    fn cancelled() -> Error {
        Error::new("CANCELLED", "Cancelled")
    }

    /// A poll during an import carried the whole preview again. The report
    /// goes out when the job ends, to every poll after that, and also beside
    /// the error of a cancelled or failed import, which returns to its list.
    #[test]
    fn a_scan_sends_its_report_only_when_done() {
        let (home, vault, roots, report) = preview("scan-report");
        let expected = core::diagnostics::import(&report).unwrap();
        let job = ScanJob {
            control: Default::default(),
            result: Mutex::new(Default::default()),
            vault,
            roots,
        };
        let status = || serde_json::to_value(scan_job_status(&job).unwrap()).unwrap();
        assert!(status()["report"].is_null(), "no report before the scan");

        {
            let mut result = job.result.lock().unwrap();
            result.report = Some(report);
            result.done = true;
        }
        assert_eq!(status()["report"], expected);
        assert_eq!(status()["report"], expected, "a second poll lost it");

        job.result.lock().unwrap().done = false;
        let running = status();
        assert!(running["report"].is_null(), "the preview was sent again");
        assert_eq!(
            running.as_object().unwrap().keys().collect::<Vec<_>>(),
            [
                "completed",
                "done",
                "error",
                "imported",
                "report",
                "stage",
                "total"
            ]
        );
        assert!(job.result.lock().unwrap().report.is_some());

        {
            let mut result = job.result.lock().unwrap();
            result.error = Some(cancelled());
            result.done = true;
        }
        let ended = status();
        assert_eq!(ended["error"]["code"], "CANCELLED");
        assert_eq!(ended["report"], expected);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_import_sends_its_report_only_when_done() {
        let (home, vault, _, report) = preview("import-report");
        let expected = core::diagnostics::import(&report).unwrap();
        let mut slot = None;
        let Ok((job, _)) = claim_import(&mut slot, vault, "x".into(), &home) else {
            panic!("the import slot was free");
        };
        let status = || serde_json::to_value(import_job_status(&job).unwrap()).unwrap();
        assert!(status()["report"].is_null(), "no report before the preview");

        {
            let mut state = job.state.lock().unwrap();
            state.report = Some(report);
            state.done = true;
        }
        assert_eq!(status()["report"], expected);
        assert_eq!(status()["report"], expected, "a second poll lost it");

        job.state.lock().unwrap().done = false;
        let running = status();
        assert!(running["report"].is_null(), "the preview was sent again");
        assert_eq!(
            running.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["done", "error", "prepared", "report", "stage"]
        );

        {
            let mut state = job.state.lock().unwrap();
            state.error = Some(cancelled());
            state.done = true;
        }
        let ended = status();
        assert_eq!(ended["error"]["code"], "CANCELLED");
        assert_eq!(ended["report"], expected);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
