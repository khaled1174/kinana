mod output;
mod skill_health_commands;
use clap::{Parser, error::ErrorKind};
use kinana::{Args, BundleCommands, Commands};
use kinana_core::{
    Error, ImportOptions, ImportReport, Result, ScanStatus, doctor, import, scan, vault::Vault,
};
use std::{path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let json = std::env::args_os().any(|arg| arg == "--json");
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            if json {
                let value = if error.kind() == ErrorKind::DisplayVersion {
                    serde_json::json!({"version": error.to_string().trim_end()})
                } else {
                    serde_json::json!({"help": error.to_string()})
                };
                return match output::emit(&value, true, "") {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(_) => ExitCode::from(1),
                };
            }
            return match error.print() {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::from(1),
            };
        }
        Err(error) => {
            output::error(&Error::new("INVALID_ARGUMENTS", error.to_string()), json);
            return ExitCode::from(1);
        }
    };
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            output::error(&error, args.json);
            ExitCode::from(if error.needs_decision { 2 } else { 1 })
        }
    }
}

/// `use --mode`, or without it the default for the project (0.8 phase 1).
fn use_mode(vault: &Vault, mode: &Option<String>, project: &std::path::Path) -> String {
    mode.clone().unwrap_or_else(|| {
        if vault.is_network_vault() {
            "copy".into()
        } else {
            kinana_core::activate::default_mode(project).into()
        }
    })
}

/// `--accept-network-project` on a command that writes records the consent
/// for the project (0.8 phase 1) after the command succeeded (security
/// review of 0.8, P1-a: a refused command records nothing). The flag itself
/// lets this one command write. A preview records nothing; a project on a
/// local disk records nothing either.
fn accept_network(
    vault: &Vault,
    project: &std::path::Path,
    accept: bool,
    preview: bool,
) -> Option<String> {
    if !accept || preview {
        return None;
    }
    kinana_core::network_projects::set(vault, project, true, false)
        .err()
        .map(|error| {
            format!("Project command completed, but network consent could not be saved: {error}")
        })
}

fn home_dir() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| Error::new("HOME_NOT_FOUND", "Cannot resolve the user's home directory"))
}

/// Whether a command builds this version's index before it runs, where an
/// upgrade left none (and `--dry-run` is not given). Only commands that write
/// build it. A command that writes nothing does not (owner, 2026-11-28 for
/// `report` and `health`, 2026-11-30 for the rest): the read commands,
/// `doctor` in its forms that do not write, `outdated`, and every preview a
/// mutating command shows before its confirmation. Where such a command reads
/// the index (`search`, `list --query`, `show`, `doctor`, the `adopt`
/// preview), it answers from an in-memory copy of the rows that build would
/// write (`kinana_core::index::IndexRead::AsBuilt`). `scan` keeps building it
/// (owner, 2026-11-30). A preview whose confirmation binds the index file
/// itself (`update`, `refresh-audit`) cannot answer for a file that does not
/// exist yet; it answers as its `--dry-run` form always has.
fn builds_index(command: &Commands) -> bool {
    match command {
        Commands::Report { .. }
        | Commands::Health { .. }
        | Commands::List { .. }
        | Commands::Search { .. }
        | Commands::Show { .. }
        | Commands::Suggest { .. }
        | Commands::Status { .. }
        | Commands::Groups
        | Commands::Outdated
        | Commands::NetworkProject { .. }
        | Commands::Bundle {
            command: BundleCommands::List | BundleCommands::Show { .. },
        } => false,
        // Plain `doctor` and the `--repair` preview; `--rebuild-index` and
        // `--repair --confirm` write.
        Commands::Doctor {
            rebuild_index,
            repair,
            confirm,
        } => *rebuild_index || (*repair && confirm.is_some()),
        // The description difference, and the batch preview.
        Commands::Review {
            ids,
            accept,
            reject,
            original,
            keep,
            confirm,
        } => {
            !((!accept && !reject && !original && !keep)
                || (*accept && confirm.is_none() && ids.len() > 1))
        }
        Commands::RefreshAudit { confirm } | Commands::Update { confirm, .. } => confirm.is_some(),
        Commands::Adopt { yes, .. } => *yes,
        // Several skills without --yes stop at CLASSIFY_CONFIRMATION_REQUIRED
        // before any call or write. One skill, or --pending, may run.
        Commands::Classify { ids, all, yes, .. } => *yes || !(*all || ids.len() > 1),
        _ => true,
    }
}

fn run(args: &Args) -> Result<u8> {
    let home = home_dir()?;
    if let Commands::Migrate {
        project,
        confirm,
        rollback,
    } = &args.command
    {
        let report = if args.dry_run || confirm.is_none() {
            kinana_core::migration::preview(&home, project, *rollback)?
        } else {
            kinana_core::migration::apply(
                &home,
                project,
                *rollback,
                confirm.as_deref().unwrap_or_default(),
            )?
        };
        let mut text = format!(
            "{}: {} -> {}\nChanged: {} | Preview: {}\nConfirmation: {}",
            report.action,
            output::path(&report.source_state),
            output::path(&report.target_state),
            report.changed,
            report.dry_run,
            report.preview_token
        );
        for item in &report.state_files {
            text.push_str(&format!(
                "\n{} {} ({}, {:o}) -> {}",
                item.operation,
                output::path(&item.from),
                item.kind,
                item.mode,
                item.to
                    .as_ref()
                    .map(|p| output::path(p))
                    .unwrap_or_else(|| "retained".into())
            ));
        }
        for item in &report.projects {
            text.push_str(&format!(
                "\nProject [{}]: {} -> {}",
                item.state,
                output::path(&item.from),
                output::path(&item.to)
            ));
        }
        for item in &report.routers {
            text.push_str(&format!(
                "\nRouter {} [{}]: {} -> {}",
                item.agent,
                item.state,
                output::path(&item.from),
                output::path(&item.to)
            ));
        }
        for path in &report.control_paths {
            text.push_str(&format!("\nControl/recovery path: {}", output::path(path)));
        }
        for warning in &report.warnings {
            text.push_str(&format!("\n{}", output::note(warning)));
        }
        output::emit(&report, args.json, &text)?;
        return Ok(if report.changed && report.dry_run && !args.dry_run {
            2
        } else {
            0
        });
    }
    let init_path = match &args.command {
        Commands::Init { path, .. } => path.clone(),
        _ => None,
    };
    if args.vault.is_some() && init_path.is_some() && args.vault != init_path {
        return Err(Error::new(
            "INVALID_ARGUMENTS",
            "Use either --vault or init --path, or specify the same path",
        ));
    }
    let root = args
        .vault
        .clone()
        .or(init_path)
        .map(Ok)
        .unwrap_or_else(|| kinana_core::settings::preferred_vault(&home))?;
    let index = kinana_core::state::index_path(&home)?;
    let vault = if matches!(args.command, Commands::Init { .. }) {
        Vault::new(root, index)
    } else if args.dry_run {
        Vault::connect_preview(root, index)?
    } else {
        Vault::connect(root, index)?
    };
    let read_only = match &args.command {
        Commands::List { .. }
        | Commands::Show { .. }
        | Commands::Health { .. }
        | Commands::Search { .. }
        | Commands::Suggest { .. }
        | Commands::Status { .. }
        | Commands::Outdated
        | Commands::Groups => true,
        Commands::Doctor {
            rebuild_index,
            repair,
            confirm,
        } => !*rebuild_index && !(*repair && confirm.is_some()),
        Commands::Scan { import_skills, .. } => !*import_skills,
        Commands::NetworkProject { accept, revoke, .. } => !*accept && !*revoke,
        Commands::RefreshAudit { confirm } => confirm.is_none(),
        Commands::Review {
            ids,
            accept,
            reject,
            original,
            keep,
            confirm,
        } => {
            (!accept && !reject && !original && !keep)
                || (*accept && confirm.is_none() && ids.len() > 1)
        }
        Commands::Bundle { command } => {
            matches!(command, BundleCommands::List | BundleCommands::Show { .. })
        }
        _ => false,
    };
    // Refused before anything touches the state or the index (0.3).
    if let Commands::Classify { agent, .. } = &args.command
        && agent == "codex"
    {
        return Err(kinana_core::agent_runner::codex_unsupported());
    }
    if !read_only && !args.dry_run {
        kinana_core::state::require_writable(&vault.index_path)?;
    }
    // Validate the consent record before any writes. The command may use
    // this one-time consent, but only saves it after the operation succeeds.
    if !args.dry_run {
        match &args.command {
            Commands::Use {
                project,
                accept_network_project: true,
                ..
            }
            | Commands::Unuse {
                project,
                accept_network_project: true,
                ..
            }
            | Commands::Adopt {
                project,
                accept_network_project: true,
                yes: true,
                ..
            } => {
                kinana_core::network_projects::status(&vault, project)?;
            }
            _ => {}
        }
    }
    // After an upgrade from the 0.1.0 beta this version's index does not exist
    // yet; that version's file is left as it is. Only a command that writes
    // builds it first (`builds_index`); `--dry-run` writes nothing, so it
    // never builds it either. The full table of commands is in
    // docs/0.7-read-commands.md.
    let builds_index = builds_index(&args.command);
    if !args.dry_run && builds_index {
        // The A2 gate refuses a risky activation before any write, the
        // index build included (docs/0.7-read-commands.md).
        match &args.command {
            Commands::Use {
                selections,
                project,
                agent,
                mode,
                include_secondary,
                accept_network_project,
                ..
            } => kinana_core::activate::refuse_risk_before_index(
                &vault,
                &kinana_core::ActivateOptions {
                    selections: selections.clone(),
                    project: project.clone(),
                    home: home.clone(),
                    agent: agent.clone(),
                    mode: use_mode(&vault, mode, project),
                    include_secondary: include_secondary.clone(),
                    dry_run: false,
                    accept_network: *accept_network_project,
                },
            )?,
            Commands::Adopt {
                project,
                agent,
                yes: true,
                accept_network_project,
            } => kinana_core::adopt::refuse_risk_before_index(
                &vault,
                &kinana_core::AdoptOptions {
                    project: project.clone(),
                    home: home.clone(),
                    agent: agent.clone(),
                    dry_run: false,
                    confirmed: true,
                    accept_network: *accept_network_project,
                },
            )?,
            _ => {}
        }
        prepare_index(&vault);
    }
    match &args.command {
        Commands::Migrate { .. } => unreachable!("handled before resolving active state"),
        Commands::Init { install_router, .. } => {
            let report = if *install_router {
                kinana_core::router::initialize(&vault, &home, args.dry_run)?
            } else {
                vault.init(args.dry_run)?
            };
            let mut text = format!(
                "{} vault: {}\nIndex: {}\nAgents: {}",
                if report.dry_run {
                    "Would initialize"
                } else if report.created {
                    "Initialized"
                } else {
                    "Existing"
                },
                output::path(&report.vault),
                output::path(&report.index),
                report
                    .agents
                    .iter()
                    .filter(|a| a.available)
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if let Some(router) = &report.router {
                for target in &router.targets {
                    text.push_str(&format!(
                        "\nRouter {}: {} ({})",
                        target.agent,
                        output::path(&target.path),
                        target.action
                    ));
                }
                for warning in &router.warnings {
                    text.push_str(&format!("\n{}", output::note(warning)));
                }
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::Add {
            input,
            all,
            select,
            allow_risky,
            suffix,
        } => {
            let options = ImportOptions {
                dry_run: args.dry_run,
                all: *all,
                select: select.clone(),
                allow_risky: *allow_risky,
                id_suffix: suffix.clone(),
                ..Default::default()
            };
            let report = import::add(
                &vault,
                input,
                &kinana_core::state::directory(&home)?.join("tmp"),
                &options,
            )?;
            output::emit(&report, args.json, &import_text(&report))?;
        }
        Commands::Scan {
            paths,
            import_skills,
            allow_risky,
        } => {
            if *import_skills {
                let options = ImportOptions {
                    dry_run: args.dry_run,
                    allow_risky: *allow_risky,
                    ..ImportOptions::default()
                };
                let report = import::import_scan(&vault, paths, &options)?;
                output::emit(&report, args.json, &import_text(&report))?;
                return Ok(0);
            }
            // The scan itself reads only; the index was built before it, as
            // for a writing command (owner, 2026-11-30). Missing vault means
            // an empty catalog.
            let known = if vault.root.join("box.toml").exists() {
                vault.records()?
            } else {
                vec![]
            };
            let report = scan::scan(paths, &known)?;
            let mut text = format!(
                "New: {}  Duplicate: {}  Variant: {}  Broken: {}",
                report.counts.new,
                report.counts.duplicate,
                report.counts.variant,
                report.counts.broken
            );
            for entry in &report.entries {
                let status = match entry.status {
                    ScanStatus::New => "new",
                    ScanStatus::Duplicate => "duplicate",
                    ScanStatus::Variant => "variant",
                    ScanStatus::Broken => "broken",
                };
                text.push_str(&format!(
                    "\n{status}\t{}{}",
                    kinana_core::names::visible(&entry.path.to_string_lossy()),
                    entry
                        .error
                        .as_ref()
                        .map(|error| format!(" — {}", kinana_core::names::visible(error)))
                        .unwrap_or_default()
                ));
            }
            for warning in &report.warnings {
                text.push_str(&format!(
                    "\nWarning: {}",
                    kinana_core::names::visible(warning)
                ));
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::List {
            brief,
            limit,
            page,
            query,
            state,
            pinned,
            category,
            stack,
            stage,
            agent,
            audit,
        } => {
            let filter = kinana_core::catalog::CatalogFilter {
                query: query.clone().unwrap_or_default(),
                state: state.clone(),
                category: category.clone(),
                stack: stack.clone(),
                stage: stage.clone(),
                agent: agent.clone(),
                audit: audit.clone(),
                pinned: *pinned,
            };
            if *brief {
                let report = kinana_core::catalog::brief(
                    &vault,
                    &filter,
                    limit.map_or(kinana_core::catalog::BRIEF_PAGE_SKILLS, usize::from),
                    page.map_or(1, |page| page as usize),
                )?;
                for warning in &report.warnings {
                    let _ = output::warning(warning);
                }
                output::emit(&report, args.json, &brief_text(&report))?;
                return Ok(0);
            }
            let report = kinana_core::catalog::list(&vault, &filter)?;
            for warning in &report.warnings {
                let _ = output::warning(warning);
            }
            let records = report
                .items
                .into_iter()
                .map(|item| item.skill)
                .collect::<Vec<_>>();
            let text = if records.is_empty() {
                "No skills in the vault.".into()
            } else {
                records
                    .iter()
                    .map(|s| format!("{}\t{}\t{}", s.id, s.category, output::row(&s.description)))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            output::emit(&records, args.json, &text)?;
        }
        Commands::Use {
            selections,
            project,
            agent,
            mode,
            include_secondary,
            confirm,
            accept_network_project,
        } => {
            let mut report = kinana_core::activate::activate_cli(
                &vault,
                &kinana_core::ActivateOptions {
                    selections: selections.clone(),
                    project: project.clone(),
                    home,
                    agent: agent.clone(),
                    mode: use_mode(&vault, mode, project),
                    include_secondary: include_secondary.clone(),
                    dry_run: args.dry_run,
                    accept_network: *accept_network_project,
                },
                confirm.as_deref(),
                args.dry_run,
            )?;
            report.warnings.extend(accept_network(
                &vault,
                &report.project,
                *accept_network_project,
                args.dry_run,
            ));
            let mut text = format!(
                "{} {} activation(s) in {}",
                if report.dry_run {
                    "Would apply"
                } else {
                    "Applied"
                },
                report.items.len(),
                output::path(&report.project)
            );
            for item in &report.items {
                text.push_str(&format!(
                    "\n{}\t{}\t{}\t{}\t{}",
                    item.id,
                    item.agent,
                    item.mode,
                    item.invocation,
                    kinana_core::names::visible(&item.target.to_string_lossy())
                ));
            }
            for suggestion in &report.gitignore_suggestions {
                text.push_str(&format!("\nSuggested .gitignore entry: {suggestion}"));
            }
            for warning in &report.warnings {
                text.push_str(&format!("\n{}", output::note(warning)));
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::NetworkProject {
            project,
            accept,
            revoke,
        } => {
            let report = if *accept || *revoke {
                kinana_core::network_projects::set(&vault, project, *accept, args.dry_run)?
            } else {
                kinana_core::network_projects::status(&vault, project)?
            };
            let text = format!(
                "{}\nNetwork volume: {}\nConsent: {}{}",
                output::path(&report.project),
                report.volume.as_deref().unwrap_or("no"),
                if report.consented {
                    "given"
                } else {
                    "not given"
                },
                if report.changed && report.dry_run {
                    " (preview)"
                } else {
                    ""
                }
            );
            output::emit(&report, args.json, &text)?;
        }
        Commands::Status { project } => {
            let report = kinana_core::status::status(&vault, project.as_deref())?;
            let mut text = String::new();
            for project in &report.projects {
                text.push_str(&format!(
                    "{}\t{}\n",
                    output::path(&project.project),
                    project.state
                ));
                for item in &project.items {
                    text.push_str(&format!(
                        "{}\t{}\t{}\t{}\n",
                        item.id,
                        item.agent,
                        item.state,
                        output::row(&item.message)
                    ));
                }
                for warning in &project.warnings {
                    text.push_str(&format!("{}\n", output::note(warning)));
                }
            }
            output::emit(&report, args.json, text.trim_end())?;
        }
        Commands::Unuse {
            ids,
            project,
            agent,
            accept_network_project,
        } => {
            let mut report = kinana_core::unuse::unuse(
                &vault,
                &kinana_core::UnuseOptions {
                    project: project.clone(),
                    ids: ids.clone(),
                    agent: agent.clone(),
                    dry_run: args.dry_run,
                    accept_network: *accept_network_project,
                },
            )?;
            report.warnings.extend(accept_network(
                &vault,
                &report.project,
                *accept_network_project,
                args.dry_run,
            ));
            let mut text = format!(
                "{} {} activation(s) in {}",
                if report.dry_run {
                    "Would remove"
                } else {
                    "Removed"
                },
                report.removed.len(),
                output::path(&report.project)
            );
            for path in &report.removed {
                text.push_str(&format!("\n{}", output::path(path)));
            }
            for warning in &report.warnings {
                text.push_str(&format!("\n{}", output::note(warning)));
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::Adopt {
            project,
            agent,
            yes,
            accept_network_project,
        } => {
            // The unconfirmed preview answers as after the build it no
            // longer runs; `--dry-run` and `--yes` read the file on disk.
            let mut report = kinana_core::adopt::adopt_with(
                &vault,
                &kinana_core::AdoptOptions {
                    project: project.clone(),
                    home,
                    agent: agent.clone(),
                    dry_run: args.dry_run,
                    confirmed: *yes,
                    accept_network: *accept_network_project,
                },
                kinana_core::index::IndexRead::AsBuilt,
            )?;
            let consent_warning = accept_network(
                &vault,
                project,
                *accept_network_project,
                args.dry_run || !*yes,
            );
            if let Some(warning) = &consent_warning {
                if let Some(activation) = &mut report.activation {
                    activation.warnings.push(warning.clone());
                } else if args.json {
                    let _ = output::warning(warning);
                }
            }
            let mut text = String::new();
            for candidate in &report.candidates {
                text.push_str(&format!(
                    "{}\t{}\t{}\t{}\n",
                    kinana_core::names::visible(&candidate.target.to_string_lossy()),
                    if candidate.eligible {
                        "eligible"
                    } else {
                        "preserved"
                    },
                    candidate.content_hash.as_deref().unwrap_or("unknown"),
                    candidate.reason
                ));
                if let Some(target) = &candidate.link_to {
                    text.push_str(&format!("  Link to: {}\n", output::path(target)));
                }
            }
            if let Some(warning) = consent_warning {
                text.push_str(&format!("{}\n", output::note(&warning)));
            }
            output::emit(&report, args.json, text.trim_end())?;
        }
        Commands::Category { id, category } => {
            let report = kinana_core::edit::set_category(&vault, id, category, args.dry_run)?;
            output::emit(
                &report,
                args.json,
                &format!("{}: category={}", id, category),
            )?;
        }
        Commands::Dimensions {
            id,
            stack,
            stage,
            clear_stack,
            clear_stage,
        } => {
            // A named option replaces that dimension; an omitted one is left alone.
            fn requested(values: &[String], clear: bool) -> Option<&[String]> {
                if clear {
                    Some(&[])
                } else if values.is_empty() {
                    None
                } else {
                    Some(values)
                }
            }
            let report = kinana_core::edit::set_dimensions(
                &vault,
                id,
                requested(stack, *clear_stack),
                requested(stage, *clear_stage),
                args.dry_run,
            )?;
            output::emit(
                &report,
                args.json,
                &format!(
                    "{}: stack=[{}] stage=[{}]{}",
                    report.id,
                    report.stack.join(", "),
                    report.stage.join(", "),
                    if report.dry_run { " (preview)" } else { "" }
                ),
            )?;
        }
        Commands::Pin { id, unset } => {
            let report = kinana_core::edit::set_pinned(&vault, id, !unset, args.dry_run)?;
            output::emit(
                &report,
                args.json,
                &format!(
                    "{}: pinned={}{}",
                    id,
                    report.pinned,
                    if report.dry_run { " (preview)" } else { "" }
                ),
            )?;
        }
        Commands::Remove { id } => {
            let report = kinana_core::remove::remove(&vault, id, args.dry_run)?;
            let mut text = format!(
                "{} skill {}",
                if report.dry_run {
                    "Would remove"
                } else {
                    "Removed"
                },
                report.id
            );
            for path in &report.removed_paths {
                text.push_str(&format!("\n{path}"));
            }
            for bundle in &report.bundles_changed {
                text.push_str(&format!("\nUpdated bundle: {bundle}"));
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::Show { id } => {
            skill_health_commands::show(&vault, id, args.json)?;
        }
        Commands::Search { query } => {
            let report = kinana_core::search::search(&vault, query)?;
            let text = if report.items.is_empty() {
                "No matching skills.".into()
            } else {
                report
                    .items
                    .iter()
                    .map(|s| format!("{}\t{}\t{}", s.id, s.category, output::row(&s.description)))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            output::emit(&report, args.json, &text)?;
        }
        Commands::Suggest { project } => {
            let report = kinana_core::suggest::suggest(&vault, project)?;
            let mut text = format!(
                "Categories: {}\nStacks: {}",
                report.categories.join(", "),
                report.stacks.join(", ")
            );
            for bundle in &report.bundles {
                text.push_str(&format!(
                    "\n{}\t{} category match(es)\t{}",
                    bundle.bundle.name,
                    bundle.match_count,
                    output::row(&bundle.bundle.title)
                ));
            }
            for skill in &report.skills {
                text.push_str(&format!(
                    "\n{}\t{}\t{}",
                    skill.id,
                    skill.category,
                    output::row(&skill.description)
                ));
            }
            for warning in &report.warnings {
                text.push_str(&format!("\n{}", output::note(warning)));
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::Classify {
            ids,
            all,
            pending,
            agent,
            model,
            effort,
            claude_events,
            yes,
            full,
            confirm,
            pi_unreviewed,
        } => {
            let report = kinana_core::classify::classify(
                &vault,
                &kinana_core::ClassifyOptions {
                    ids: ids.clone(),
                    all: *all,
                    pending: *pending,
                    agent: agent.clone(),
                    confirmed: *yes,
                    dry_run: args.dry_run,
                    full: *full,
                    claude_model: model.clone(),
                    claude_effort: effort.clone(),
                    claude_events: *claude_events,
                    pi_confirmation: confirm.clone(),
                    pi_unreviewed: pi_unreviewed.clone(),
                    pi_resume: false,
                },
            )?;
            let mut text = format!(
                "Selected: {}  Estimated agent calls: {}  Attempts: {}\nEstimated input tokens: {} fixed/call; {} fixed total + {} skill text = {} total (retry ceiling {})",
                report.selected,
                report.estimated_agent_calls,
                report.agent_calls,
                report.estimated_tokens.fixed_tokens_per_call,
                report.estimated_tokens.fixed_tokens_total,
                report.estimated_tokens.skill_tokens_total,
                report.estimated_tokens.total_input_tokens,
                report.estimated_tokens.retry_limit_input_tokens
            );
            if let Some(pi) = &report.pi_confirmation {
                text.push_str(&format!(
                    "\nPi (experimental) may classify {} skills if Claude does not: provider {}, model {}{}, up to {} calls. To allow it, repeat for exactly these skills with --confirm {}",
                    pi.skills,
                    pi.provider,
                    pi.model,
                    if pi.model_default {
                        " (Pi's default for this provider)"
                    } else {
                        ""
                    },
                    pi.max_calls,
                    pi.token
                ));
            }
            for item in &report.items {
                text.push_str(&format!(
                    "\n{}\t{}\t{}",
                    item.id, item.category, item.classified_by
                ));
                for warning in &item.warnings {
                    text.push_str(&format!("\n{}", output::note(warning)));
                }
            }
            for warning in &report.warnings {
                text.push_str(&format!("\n{}", output::note(warning)));
            }
            if let Some(stopped) = &report.stopped {
                output::warning(&format!(
                    "Classification stopped ({}): {} Classified {}; not classified: {}.",
                    stopped.reason_code,
                    stopped.message,
                    stopped.classified,
                    stopped.remaining.len()
                ))?;
            }
            for item in &report.skipped {
                text.push_str(&format!(
                    "\nSkipped {} ({}: {}, {} attempts)",
                    item.id, item.agent, item.reason_code, item.attempts
                ));
            }
            // Contract 11 (owner, 2026-11-24): `auto_approved` in --json.
            if let Some(approved) = &report.auto_approved {
                let one = approved.ids.len() == 1;
                text.push_str(&format!(
                    "\nApproved automatically: the proposed description{} of {} skill{} that {} not risky, in commit {}: {}. `kinana undo` reverts this approval only.",
                    if one { "" } else { "s" },
                    approved.ids.len(),
                    if one { "" } else { "s" },
                    if one { "is" } else { "are" },
                    approved.commit,
                    approved.ids.join(", ")
                ));
            }
            // KIN-27 (owner, 2026-12-04): a new sentence without a quote
            // from the skill stops the automatic approval.
            for item in &report.items {
                let Some(refused) = &item.auto_approval_refused else {
                    continue;
                };
                let dropped = refused
                    .sentences
                    .iter()
                    .filter(|s| {
                        s.reason_code.as_deref()
                            == Some(kinana_core::description_support::ORIGINAL_SENTENCE_DROPPED)
                    })
                    .count();
                // Security re-review of 0.8 (N1): a sentence of the current description left out.
                if refused.reason_code == kinana_core::review::DESCRIPTION_DROPS_ORIGINAL {
                    text.push_str(&format!(
                        "\nNot approved automatically: {}: the proposed description leaves out {} sentence{} of the current description. `kinana review {}` shows {}.",
                        item.id,
                        dropped,
                        if dropped == 1 { "" } else { "s" },
                        item.id,
                        if dropped == 1 { "it" } else { "them" },
                    ));
                    continue;
                }
                if refused.reason_code != kinana_core::review::DESCRIPTION_UNSUPPORTED {
                    continue;
                }
                let unsupported =
                    refused.sentences.iter().filter(|s| !s.supported).count() - dropped;
                text.push_str(&format!(
                    "\nNot approved automatically: {}: {} new sentence{} of the proposed description {} no quote from SKILL.md or references/. `kinana review {}` shows {}.",
                    item.id,
                    unsupported,
                    if unsupported == 1 { "" } else { "s" },
                    if unsupported == 1 { "has" } else { "have" },
                    item.id,
                    if unsupported == 1 { "it" } else { "them" },
                ));
            }
            output::emit(&report, args.json, &text)?;
            if report.stopped.as_ref().is_some_and(|s| {
                kinana_core::classify::STOPS_THAT_ASK.contains(&s.reason_code.as_str())
            }) || (report.stopped.is_none() && !report.skipped.is_empty())
            {
                return Ok(2);
            }
        }
        Commands::Review {
            ids,
            accept,
            confirm,
            ..
        } if ids.len() > 1 || confirm.is_some() => {
            if !accept {
                return Err(Error::new(
                    "INVALID_ARGUMENTS",
                    "Several skills can only be reviewed together with --accept",
                ));
            }
            let report =
                kinana_core::review::accept_many(&vault, ids, confirm.as_deref(), args.dry_run)?;
            let mut text = String::new();
            for item in &report.items {
                text.push_str(&format!(
                    "{}\nCurrent:\n{}\nProposed:\n{}\n\n",
                    item.id, item.current, item.proposed
                ));
            }
            if report.committed {
                text.push_str(&format!(
                    "Accepted {} descriptions in one change; `kinana undo` reverts them together.",
                    report.items.len()
                ));
            } else if report.requires_confirmation {
                text.push_str(&format!(
                    "Review the {} descriptions above, then repeat with --confirm {}",
                    report.items.len(),
                    report.preview_token
                ));
            } else {
                text.push_str("Preview only; nothing was written.");
            }
            output::emit(&report, args.json, &text)?;
            return Ok(if report.requires_confirmation && !args.dry_run {
                2
            } else {
                0
            });
        }
        Commands::Review {
            ids,
            accept,
            reject,
            original,
            keep,
            ..
        } => {
            let id = &ids[0];
            let decision = if *accept {
                kinana_core::ReviewDecision::Accept
            } else if *reject {
                kinana_core::ReviewDecision::Reject
            } else if *original {
                kinana_core::ReviewDecision::Original
            } else if *keep {
                kinana_core::ReviewDecision::Keep
            } else {
                kinana_core::ReviewDecision::Preview
            };
            let report = kinana_core::review::review(&vault, id, decision, args.dry_run)?;
            let mut text = format!(
                "{} — {}\nOriginal:\n{}\nCurrent:\n{}\nProposed:\n{}\nActive: {}",
                report.id,
                report.decision,
                report.original,
                report.current,
                report.proposed.as_deref().unwrap_or("(none)"),
                report.active
            );
            // KIN-27: each new sentence with its quote; the quote and file
            // name are agent output, shown as data.
            let (dropped, new): (Vec<_>, Vec<_>) = report.support.iter().partition(|sentence| {
                sentence.reason_code.as_deref()
                    == Some(kinana_core::description_support::ORIGINAL_SENTENCE_DROPPED)
            });
            if !new.is_empty() {
                text.push_str("\nNew sentences:");
            }
            for sentence in new {
                let file = sentence
                    .file
                    .as_deref()
                    .unwrap_or("a file outside the skill");
                if sentence.supported {
                    text.push_str(&format!("\n  supported: {}", sentence.sentence));
                    if let Some(quote) = &sentence.quote {
                        text.push_str(&format!("\n    quote from {file}: \"{quote}\""));
                    }
                } else {
                    text.push_str(&format!(
                        "\n  NO QUOTE FROM THE SKILL ({}): {}",
                        sentence.reason_code.as_deref().unwrap_or("QUOTE_MISSING"),
                        sentence.sentence
                    ));
                    if let Some(quote) = &sentence.quote {
                        text.push_str(&format!("\n    the agent's quote from {file}: \"{quote}\""));
                    }
                }
            }
            // Security re-review of 0.8 (N1): a sentence of the current
            // description that the proposal leaves out.
            if !dropped.is_empty() {
                text.push_str("\nDropped from the current description:");
            }
            for sentence in dropped {
                text.push_str(&format!("\n  {}", sentence.sentence));
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::Outdated => {
            let report = kinana_core::source_updates::outdated(&vault, None)?;
            let text = report
                .items
                .iter()
                .map(|item| {
                    format!(
                        "{}\t{}\t{} -> {}{}",
                        item.id,
                        item.status,
                        item.old_commit.as_deref().unwrap_or("-"),
                        item.new_commit.as_deref().unwrap_or("-"),
                        item.error.as_ref().map_or(String::new(), |error| format!(
                            "\n  {}: {}",
                            error.reason_code,
                            output::row(&error.message)
                        ))
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            output::emit(&report, args.json, &text)?;
            return Ok(if report.complete { 0 } else { 1 });
        }
        Commands::Update {
            id,
            reference,
            confirm,
            allow_risky,
        } => {
            let report = kinana_core::source_updates::update(
                &vault,
                &kinana_core::source_updates::UpdateOptions {
                    id: id.clone(),
                    reference: reference.clone(),
                    confirm: confirm.clone(),
                    allow_risky: *allow_risky,
                    dry_run: args.dry_run,
                },
                None,
            )?;
            let mut text = format!(
                "{}: {}\n{} -> {}\nAudit: {} -> {}\nBuilt copy audit: {}",
                report.id,
                report.status,
                report.old_commit,
                report.new_commit,
                report.old_audit.level,
                report.new_audit.level,
                report.built_audit.level
            );
            for file in &report.files {
                // The source names the file: a line break in it must not
                // start a line of its own in what the user confirms.
                let path = file.path.display().to_string();
                let shown = kinana_core::names::visible(&path);
                text.push_str(&format!(
                    "\n{} {}\nold={:?}\nnew={:?}",
                    file.change, shown, file.old, file.new
                ));
                if let Some(diff) = &file.unified_diff {
                    text.push('\n');
                    let header = |path: &str| format!("--- a/{path}\n+++ b/{path}\n");
                    match diff.strip_prefix(&header(&path)) {
                        Some(lines) => {
                            text.push_str(&header(&shown));
                            text.push_str(lines);
                        }
                        None => text.push_str(diff),
                    }
                }
                if file.truncated {
                    text.push_str("\nWARNING: text omitted because the preview size limit was reached; hashes remain available.");
                }
            }
            for finding in &report.new_audit.details {
                text.push_str(&format!(
                    "\nAudit finding: {}",
                    serde_json::to_string(finding)
                        .map_err(|e| Error::new("JSON_ERROR", e.to_string()))?
                ));
            }
            // 0.10 item 9 (N2): the findings of the built copy, which the
            // gate reads at confirmation.
            for finding in &report.built_audit.details {
                text.push_str(&format!(
                    "\nBuilt copy finding: {}",
                    serde_json::to_string(finding)
                        .map_err(|e| Error::new("JSON_ERROR", e.to_string()))?
                ));
            }
            for warning in &report.warnings {
                text.push_str(&format!(
                    "\nWARNING: {}\nOriginal before: {}\nOriginal after: {}",
                    warning.reason_code,
                    warning.old_description.as_deref().unwrap_or("-"),
                    warning.new_description.as_deref().unwrap_or("-")
                ));
            }
            if !report.approvable {
                text.push_str(&format!(
                    "\n{}: {}",
                    report.reason_code.as_deref().unwrap_or("-"),
                    update_blocked_text(&report.linked_projects)
                ));
            } else if report.requires_confirmation {
                text.push_str(&format!(
                    "\nReview the preview, then repeat with --confirm {}{}",
                    report.preview_token,
                    if report.risk_approval_required {
                        " --allow-risky"
                    } else {
                        ""
                    }
                ));
            }
            output::emit(&report, args.json, &text)?;
            // Refused whatever is passed: a refusal, as the error it was.
            return Ok(
                if (report.requires_confirmation && !args.dry_run) || !report.approvable {
                    2
                } else {
                    0
                },
            );
        }
        Commands::RefreshAudit { confirm } => {
            let report = refresh_audit(&vault, &home, confirm.as_deref(), args.dry_run)?;
            output::emit(&report, args.json, &refresh_audit_text(&report))?;
            return Ok(if report.requires_confirmation && !args.dry_run {
                2
            } else {
                0
            });
        }
        Commands::Build { id } => {
            let ids = id.iter().cloned().collect::<Vec<_>>();
            let report = kinana_core::build::build_command(&vault, &ids, args.dry_run)?;
            let mut text = report
                .items
                .iter()
                .map(|item| {
                    format!(
                        "{}\t{}\t{}",
                        item.id,
                        item.description_source,
                        if item.changed { "changed" } else { "unchanged" }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            text.push_str(&finder_note(&report.finder_files_removed, report.dry_run));
            output::emit(&report, args.json, &text)?;
        }
        Commands::Groups => {
            let report = kinana_core::groups::discover(&vault)?;
            let mut text = report
                .candidates
                .iter()
                .map(|candidate| {
                    format!(
                        "{}\t{}\t{}",
                        candidate.skill_ids.join(", "),
                        candidate
                            .category
                            .as_deref()
                            .unwrap_or("(multiple categories)"),
                        candidate.reasons.join("; ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            if text.is_empty() {
                text.push_str("No same-function candidates.");
            }
            for warning in &report.warnings {
                text.push_str(&format!("\n{}", output::note(warning)));
            }
            output::emit(&report, args.json, &text)?;
        }
        Commands::Bundle { command } => match command {
            BundleCommands::Create { file } => {
                let report = kinana_core::bundles::create(&vault, file, args.dry_run)?;
                output::emit(&report, args.json, &bundle_text(&report))?;
            }
            BundleCommands::Edit { name, file } => {
                let report = kinana_core::bundles::edit(&vault, name, file, args.dry_run)?;
                output::emit(&report, args.json, &bundle_text(&report))?;
            }
            BundleCommands::List => {
                let report =
                    kinana_core::bundles::views(&vault, kinana_core::bundles::list(&vault)?);
                let text = report
                    .iter()
                    .map(|bundle| {
                        format!(
                            "{}\t{}\t{} skills ({} risky)",
                            bundle.name,
                            output::row(&bundle.title),
                            bundle.skills.len(),
                            bundle.risky_members
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                output::emit(&report, args.json, &text)?;
            }
            BundleCommands::Show { name } => {
                let report = kinana_core::bundles::views(
                    &vault,
                    vec![kinana_core::bundles::read(&vault, name)?],
                )
                .remove(0);
                let mut text = format!(
                    "{} — {}\nAgents: {}",
                    report.name,
                    report.title,
                    report.agents.join(", ")
                );
                for skill in &report.skills {
                    text.push_str(&format!(
                        "\n{}\t{}\t{}\t{}",
                        skill.member.id,
                        skill.member.role,
                        output::row(skill.member.group.as_deref().unwrap_or("")),
                        skill.audit_level
                    ));
                }
                output::emit(&report, args.json, &text)?;
            }
            BundleCommands::Delete { name } => {
                let report = kinana_core::bundles::delete(&vault, name, args.dry_run)?;
                let text = format!(
                    "{} bundle {}",
                    if report.dry_run {
                        "Would delete"
                    } else {
                        "Deleted"
                    },
                    report.name
                );
                output::emit(&report, args.json, &text)?;
            }
        },
        Commands::Report {
            id,
            agent,
            tried,
            expected,
            happened,
            fix,
            outcome,
        } => {
            let input = kinana_core::skill_health::ReportInput {
                skill_id: id.clone(),
                agent: agent.clone(),
                outcome: outcome.clone(),
                tried: tried.clone(),
                expected: expected.clone(),
                happened: happened.clone(),
                fix: fix.clone(),
            };
            skill_health_commands::report(&vault, &input, args.dry_run, args.json)?;
        }
        Commands::Health {
            id,
            text: with_text,
        } => {
            skill_health_commands::health(&vault, id, *with_text, args.json)?;
        }
        Commands::Undo => {
            let report = vault.undo(args.dry_run)?;
            let mut text = format!(
                "{} {}",
                if report.dry_run {
                    "Would revert"
                } else {
                    "Reverted"
                },
                report.reverted_commit
            );
            text.push_str(&finder_note(&report.finder_files_removed, report.dry_run));
            output::emit(&report, args.json, &text)?;
        }
        Commands::Doctor {
            repair: true,
            confirm,
            ..
        } => {
            let report =
                kinana_core::repair::repair(&vault, &home, confirm.as_deref(), args.dry_run)?;
            output::emit(&report, args.json, &repair_text(&report))?;
            return Ok(0);
        }
        Commands::Doctor { rebuild_index, .. } => {
            // Plain `doctor` no longer builds the index: it answers as after
            // that build. `--dry-run` reads the file on disk, as before.
            let report = if *rebuild_index || args.dry_run {
                doctor::run(&vault, &home, *rebuild_index, args.dry_run)?
            } else {
                doctor::check_with(&vault, &home, kinana_core::index::IndexRead::AsBuilt)?
            };
            let mut text = report
                .checks
                .iter()
                .map(|c| {
                    // Messages name vault paths, which may come from a skill's
                    // author: nothing in them may act on the terminal.
                    format!(
                        "{} {}: {}",
                        if c.passed { "OK" } else { "FAIL" },
                        c.name,
                        output::single_line(&c.message)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            if let Some(rebuild) = &report.rebuild {
                text.push_str(&format!(
                    "\n{} index ({}): {} skills, {} group memberships, {} projects, {} activations",
                    if rebuild.dry_run {
                        "Would rebuild"
                    } else {
                        "Rebuilt"
                    },
                    rebuild.mode,
                    rebuild.skills,
                    rebuild.groups,
                    rebuild.projects,
                    rebuild.activations
                ));
                if let Some(backup) = &rebuild.backup {
                    text.push_str(&format!(
                        "\nPreserved previous index: {}",
                        output::path(backup)
                    ));
                }
            }
            for warning in &report.warnings {
                text.push_str(&format!("\n{}", output::note(warning)));
            }
            output::emit(&report, args.json, &text)?;
            return Ok(if report.healthy || (*rebuild_index && args.dry_run) {
                0
            } else {
                1
            });
        }
    }
    Ok(0)
}

/// One line per skill and per bundle. Every field is text written by a skill
/// or bundle author, so each one is confined to its own tab-separated column.
/// Build this version's index where an upgrade left none. Best effort: the
/// command still runs and reports the index as it finds it, and the reason a
/// build did not happen is shown rather than swallowed.
fn prepare_index(vault: &Vault) {
    // A writer lease held elsewhere is most likely another command building
    // this same index; wait for it briefly instead of finding no index.
    let mut waits = 30;
    loop {
        match kinana_core::index::ensure_built(vault) {
            Ok(_) => return,
            Err(error) if error.code == "STATE_BUSY" && waits > 0 => {
                waits -= 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(error) => {
                let _ = output::warning(&format!(
                    "the index for this version was not built ({}: {})",
                    error.code, error.message
                ));
                return;
            }
        }
    }
}

/// Names the Finder files `build` or `undo` removed before checking hashes.
/// Each name comes from the disk, so nothing in it may act on the terminal.
/// Every path in the shared escape form, every list complete: what the user
/// confirms is exactly what will be done.
fn repair_text(report: &kinana_core::DoctorRepairReport) -> String {
    use kinana_core::names::visible;
    let mut text = String::new();
    let section = |text: &mut String, title: &str, paths: &[String]| {
        if paths.is_empty() {
            return;
        }
        text.push_str(&format!("{title} ({}):\n", paths.len()));
        for path in paths {
            text.push_str(&format!("  {}\n", visible(path)));
        }
    };
    let preview = report.dry_run;
    section(
        &mut text,
        if preview {
            "Would return to the last commit"
        } else {
            "Returned to the last commit"
        },
        &report.restore,
    );
    section(
        &mut text,
        if preview {
            "Would unstage (what is on disk stays)"
        } else {
            "Unstaged (what is on disk stays)"
        },
        &report.unstage,
    );
    section(
        &mut text,
        if preview {
            "Would recreate empty directories"
        } else {
            "Recreated empty directories"
        },
        &report.recreate_directories,
    );
    section(
        &mut text,
        if preview {
            "Would move private stages into the backup"
        } else {
            "Moved private stages into the backup"
        },
        &report.staging_removed,
    );
    section(
        &mut text,
        "Left alone, move these out of the vault yourself first",
        &report.blocked,
    );
    section(
        &mut text,
        "Not in the last commit, left where they are",
        &report.untracked,
    );
    if !preview {
        section(&mut text, "Backed up before replacing", &report.backed_up);
    }
    if let Some(directory) = &report.backup_directory {
        text.push_str(&format!(
            "{}: {}\n",
            if preview { "Backup folder" } else { "Backup" },
            visible(&directory.to_string_lossy())
        ));
    }
    for warning in &report.warnings {
        text.push_str(&format!("Warning: {}\n", output::single_line(warning)));
    }
    if preview {
        if report.preview_token.is_empty() {
            text.push_str("Nothing to repair.");
        } else {
            text.push_str(&format!(
                "To do exactly this, run:\nkinana doctor --repair --confirm {}",
                report.preview_token
            ));
        }
    } else if let Some(after) = &report.after {
        text.push_str(if after.healthy {
            "Doctor now reports a healthy vault."
        } else {
            "Doctor still reports problems; run kinana doctor (kinana build regenerates dist)."
        });
    }
    text.trim_end().to_owned()
}

fn finder_note(files: &[String], dry_run: bool) -> String {
    if files.is_empty() {
        return String::new();
    }
    format!(
        "\n{} Finder .DS_Store file(s) that were the only difference in their skill: {}",
        if dry_run { "Would remove" } else { "Removed" },
        files
            .iter()
            .map(|file| kinana_core::names::visible(file))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn brief_text(report: &kinana_core::catalog::BriefCatalog) -> String {
    use output::single_line as clean;
    let mut text = format!(
        "Skills: {} of {} (page {} of {})",
        report.skills.len(),
        report.total,
        report.page,
        report.pages
    );
    for skill in &report.skills {
        text.push_str(&format!(
            "\n{}\t{}\tstack={}\tstage={}\trole={}\tuse={}\tnot={}\tdesc={}",
            clean(&skill.id),
            clean(&skill.category),
            clean(&skill.stack.join(",")),
            clean(&skill.stage.join(",")),
            clean(&skill.role),
            clean(&skill.when_to_use),
            clean(&skill.when_not),
            clean(&skill.description)
        ));
    }
    text.push_str(&format!(
        "\nBundles: {} of {}",
        report.bundles.len(),
        report.bundles_total
    ));
    for bundle in &report.bundles {
        match (&bundle.title, &bundle.skills) {
            (Some(title), Some(skills)) => text.push_str(&format!(
                "\n{}\t{}\t{}",
                clean(&bundle.name),
                clean(title),
                skills
                    .iter()
                    .map(|member| format!("{}={}", clean(&member.id), clean(&member.role)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            _ => text.push_str(&format!(
                "\n{}\tmembers={}",
                clean(&bundle.name),
                bundle.members
            )),
        }
    }
    if !report.hint.is_empty() {
        text.push_str(&format!("\nHint: {}", report.hint));
    }
    text
}

fn import_text(report: &ImportReport) -> String {
    let mut text = format!(
        "{}Imported: {}  Duplicates: {}  Variants: {}",
        if report.dry_run { "Preview — " } else { "" },
        report.imported.len(),
        report.duplicates.len(),
        report.variants.len()
    );
    if report.requires_preparation {
        text.push_str("\nSource preparation is required before listing and inspecting skills; no files were changed.");
    }
    for item in &report.items {
        text.push_str(&format!(
            "\n{}\t{}\t{:?}\t{}\t{}",
            kinana_core::names::visible(item.name.as_deref().unwrap_or("(invalid)")),
            kinana_core::names::visible(item.id.as_deref().unwrap_or("-")),
            item.status,
            item.audit.level,
            kinana_core::names::visible(&item.path.to_string_lossy())
        ));
    }
    for warning in &report.warnings {
        text.push_str(&format!("\n{}", output::note(warning)));
    }
    text
}

fn bundle_text(report: &kinana_core::BundleSaveReport) -> String {
    let mut text = format!(
        "{} {}: {}\nPath: {}\nChanged: {}  Committed: {}",
        if report.dry_run { "Would" } else { "Bundle" },
        report.operation,
        report.bundle.name,
        output::path(&report.path),
        report.changed,
        report.committed
    );
    for warning in &report.warnings {
        text.push_str(&format!("\n{}", output::note(warning)));
    }
    text
}

/// `refresh-audit`: the stored audits next to the current rules (rules version 3).
#[derive(serde::Serialize)]
struct RefreshAuditReport {
    #[serde(flatten)]
    upgrade: kinana_core::audit::RulesUpgrade,
    changed: bool,
    preview_token: String,
    requires_confirmation: bool,
    dry_run: bool,
    committed: bool,
}

fn refresh_audit(
    vault: &Vault,
    home: &std::path::Path,
    confirm: Option<&str>,
    dry_run: bool,
) -> Result<RefreshAuditReport> {
    use kinana_core::settings::{self, Action};
    let plan = settings::preview(vault, home, &Action::RefreshAudit)?;
    let upgrade = plan.audit.clone().unwrap_or_default();
    let mut report = RefreshAuditReport {
        upgrade,
        changed: plan.changed,
        preview_token: plan.token.clone(),
        requires_confirmation: plan.changed,
        dry_run,
        committed: false,
    };
    let Some(token) = confirm else {
        return Ok(report);
    };
    if token != plan.token {
        return Err(Error::new(
            "SETTINGS_PREVIEW_CHANGED",
            "The vault changed since the preview; preview the re-audit again",
        ));
    }
    report.requires_confirmation = false;
    if !dry_run {
        report.committed =
            settings::apply_controlled(vault, home, &Action::RefreshAudit, token, None)?.committed;
    }
    Ok(report)
}

/// Why a source update cannot be confirmed (RISKY_STAGE_EXPOSED, 0.10 item
/// 9): the projects that link the skill, and what to do.
fn update_blocked_text(linked: &[std::path::PathBuf]) -> String {
    let names = linked
        .iter()
        .map(|path| {
            path.file_name().map_or_else(
                || output::path(path),
                |name| kinana_core::names::visible(&name.to_string_lossy()),
            )
        })
        .collect::<Vec<_>>();
    if names.is_empty() {
        "the built copy would be risky while an agent's skills folder links it; remove that link, then review a new preview".to_owned()
    } else {
        format!(
            "the built copy would be risky while it is enabled by link in: {}; switch it to a copy there or turn it off, then review a new preview",
            names.join(", ")
        )
    }
}

fn refresh_audit_text(report: &RefreshAuditReport) -> String {
    let upgrade = &report.upgrade;
    let mut text = format!(
        "Audit rules version {}: {} skill(s) audited with older rules. Raised: {}  Lowered: {}  Unchanged: {}",
        upgrade.rules_version,
        upgrade.older,
        upgrade.raised.len(),
        upgrade.lowered.len(),
        upgrade.unchanged
    );
    for (label, changes) in [("Raised", &upgrade.raised), ("Lowered", &upgrade.lowered)] {
        for change in changes {
            text.push_str(&format!(
                "\n{label}: {} {} -> {}",
                change.id, change.from, change.to
            ));
        }
    }
    if report.committed {
        text.push_str("\nRe-audited every skill in one commit; `kinana undo` reverts it.");
    } else if report.requires_confirmation {
        text.push_str(&format!(
            "\nNothing changed. To re-audit every skill, repeat with --confirm {}",
            report.preview_token
        ));
    } else if !report.changed {
        text.push_str("\nStored audits already match the current rules.");
    }
    text
}
