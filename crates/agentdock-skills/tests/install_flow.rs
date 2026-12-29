use std::collections::BTreeMap;
use std::io::Write;

use agentdock_adapters::{AdapterEnvironment, AgentRegistry};
use agentdock_backup::BackupStore;
use agentdock_core::AgentDockError;
use agentdock_core::paths::AppPaths;
use agentdock_core::plan_store::PlanStore;
use agentdock_skills::{
    SkillDistributionRequest, SkillInstallPlanRequest, SkillRemovePlanRequest, SkillScanRequest,
    SkillService, SkillSourceInput,
};
use agentdock_storage::Database;

const SKILL_MD: &str = r#"---
name: demo-skill
description: A harmless test skill that writes documentation.
version: 1.2.3
license: MIT
metadata:
  category: testing
---

# Demo

Write a short note. Do not access the network.
"#;

fn fixture() -> (
    tempfile::TempDir,
    SkillService,
    AgentRegistry,
    AppPaths,
    Database,
    BackupStore,
) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::from_home(tmp.path().join("app-home")).expect("paths");
    paths.ensure().expect("ensure");
    let db = Database::open(&paths.db_path).expect("db");
    let backups = BackupStore::new(paths.clone(), db.clone());
    let plans = PlanStore::new();
    let service = SkillService::new(paths.clone(), db.clone(), backups.clone(), plans, 5).expect("service");
    let env = AdapterEnvironment::with_home(tmp.path().join("home"));
    let registry = AgentRegistry::new(env, &BTreeMap::new());
    (tmp, service, registry, paths, db, backups)
}

fn write_demo_skill(tmp: &tempfile::TempDir) -> std::path::PathBuf {
    let source = tmp.path().join("source").join("demo-skill");
    std::fs::create_dir_all(source.join("scripts")).expect("mkdir");
    std::fs::write(source.join("SKILL.md"), SKILL_MD).expect("write skill");
    std::fs::write(
        source.join("scripts").join("run.sh"),
        "#!/bin/sh\necho documentation\n",
    )
    .expect("write script");
    source
}

#[test]
fn local_skill_install_distribute_list_remove_and_restore() {
    let (tmp, service, registry, paths, db, backups) = fixture();
    let source = write_demo_skill(&tmp);

    let inspection = service
        .inspect_source(SkillSourceInput::Local {
            path: source.to_string_lossy().to_string(),
        })
        .expect("inspect");
    assert_eq!(inspection.candidates.len(), 1);
    assert!(
        inspection.candidates[0].valid,
        "{:?}",
        inspection.candidates[0].warnings
    );
    let candidate_id = inspection.candidates[0].id.clone();

    let plans = service
        .plan_install(
            &registry,
            SkillInstallPlanRequest {
                inspection_id: inspection.inspection_id.clone(),
                candidate_ids: vec![candidate_id],
                agent_ids: vec!["codex".into(), "claude-code".into()],
                scope: agentdock_core::models::Scope::Global,
                workspace: None,
                overwrite: false,
            },
        )
        .expect("plan");
    assert_eq!(plans.len(), 1);
    let plan = &plans[0];
    assert_eq!(plan.agent_ids.len(), 2);
    assert_eq!(plan.changes.len(), 4); // SKILL.md + script, two agents
    assert!(plan.security_report.is_some());
    assert!(!plan.security_report.as_ref().expect("report").blocked);

    let result = service.execute_install_plan(plan.clone()).expect("install");
    assert_eq!(result.status, "completed");
    let home = tmp.path().join("home");
    let codex_target = home.join(".agents").join("skills").join("demo-skill");
    let claude_target = home.join(".claude").join("skills").join("demo-skill");
    assert!(codex_target.join("SKILL.md").is_file());
    assert!(claude_target.join("scripts").join("run.sh").is_file());

    let library_paths = std::fs::read_dir(&paths.library_dir)
        .expect("library")
        .flatten()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    assert_eq!(
        library_paths.len(),
        1,
        "one content-addressed library copy expected"
    );

    let active = db.list_skill_installations().expect("installations");
    assert_eq!(active.len(), 2);
    assert!(active.iter().all(|row| row.management_mode == "managed_copy"));

    let summaries = service.list_skill_summaries(&registry, None).expect("summaries");
    let demo = summaries
        .iter()
        .find(|summary| summary.name == "demo-skill")
        .expect("demo summary");
    assert!(
        demo.installations
            .iter()
            .any(|install| install.agent_id == "codex")
    );
    assert!(
        demo.installations
            .iter()
            .any(|install| install.agent_id == "claude-code")
    );
    assert_eq!(demo.managed_installation_ids.len(), 2);
    assert_eq!(demo.version_label, "1.2.3");
    // The bundled script produces an informational SEC-SCRIPT-PRESENT finding,
    // so the honest status is "findings", not "clean".
    assert_eq!(demo.security_status, "findings");
    assert!(
        demo.installations
            .iter()
            .any(|install| install.agent_id == "cursor" && install.read_only)
    );

    // A second plan can scan the installed copy, but remove only managed copies.
    let scan = service
        .scan_skill(
            &registry,
            SkillScanRequest {
                directory: codex_target.clone(),
                workspace: None,
            },
        )
        .expect("scan installed");
    assert!(!scan.blocked);

    let remove_plan = service
        .plan_remove(
            &registry,
            SkillRemovePlanRequest {
                skill_name: "demo-skill".into(),
                content_hash: None,
                agent_ids: Some(vec!["codex".into()]),
            },
        )
        .expect("remove plan");
    service.execute_remove_plan(remove_plan).expect("remove");
    assert!(!codex_target.exists());
    assert!(claude_target.exists());

    let active = db.list_skill_installations().expect("installations");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].agent_id, "claude-code");

    // Restore the backup from the first install transaction: both created files
    // are removed by the restore plan.
    let backups_list = backups.list_backups().expect("backups");
    assert!(!backups_list.is_empty());
    let install_backup = backups_list
        .iter()
        .find(|backup| backup.trigger == "skill_install")
        .expect("install backup");
    let restore_plan = backups.plan_restore(&install_backup.id).expect("restore plan");
    backups
        .transaction_engine()
        .execute(&restore_plan, None)
        .expect("restore");
    assert!(!claude_target.exists());
}

#[test]
fn distributes_from_library_without_another_source_inspection() {
    let (tmp, service, registry, _paths, db, _backups) = fixture();
    let source = write_demo_skill(&tmp);
    let inspection = service
        .inspect_source(SkillSourceInput::Local {
            path: source.to_string_lossy().to_string(),
        })
        .expect("inspect");
    let content_hash = inspection.candidates[0]
        .content_hash
        .clone()
        .expect("candidate content hash");
    let install_plan = service
        .plan_install(
            &registry,
            SkillInstallPlanRequest {
                inspection_id: inspection.inspection_id,
                candidate_ids: vec![inspection.candidates[0].id.clone()],
                agent_ids: vec!["codex".into()],
                scope: agentdock_core::models::Scope::Global,
                workspace: None,
                overwrite: false,
            },
        )
        .expect("plan")
        .remove(0);
    service.execute_install_plan(install_plan).expect("install");
    assert_eq!(db.list_skill_installations().expect("list").len(), 1);

    let distribution = service
        .plan_distribute(
            &registry,
            SkillDistributionRequest {
                skill_name: "demo-skill".into(),
                content_hash,
                agent_ids: vec!["claude-code".into(), "cursor".into()],
                scope: agentdock_core::models::Scope::Global,
                workspace: None,
                overwrite: false,
            },
        )
        .expect("plan distribution");
    assert_eq!(distribution.changes.len(), 4);
    service.execute_install_plan(distribution).expect("distribute");
    let home = tmp.path().join("home");
    assert!(
        home.join(".claude")
            .join("skills")
            .join("demo-skill")
            .join("SKILL.md")
            .is_file()
    );
    assert!(
        home.join(".cursor")
            .join("skills")
            .join("demo-skill")
            .join("SKILL.md")
            .is_file()
    );
    assert_eq!(db.list_skill_installations().expect("list").len(), 3);
}

#[test]
fn remove_refuses_skill_modified_after_install() {
    let (tmp, service, registry, _paths, _db, _backups) = fixture();
    let source = write_demo_skill(&tmp);
    let inspection = service
        .inspect_source(SkillSourceInput::Local {
            path: source.to_string_lossy().to_string(),
        })
        .expect("inspect");
    let plan = service
        .plan_install(
            &registry,
            SkillInstallPlanRequest {
                inspection_id: inspection.inspection_id,
                candidate_ids: vec![inspection.candidates[0].id.clone()],
                agent_ids: vec!["codex".into()],
                scope: agentdock_core::models::Scope::Global,
                workspace: None,
                overwrite: false,
            },
        )
        .expect("plan")
        .remove(0);
    service.execute_install_plan(plan).expect("install");
    let installed = tmp
        .path()
        .join("home")
        .join(".agents")
        .join("skills")
        .join("demo-skill")
        .join("SKILL.md");
    std::fs::write(&installed, format!("{SKILL_MD}\nExternal local edit.\n")).expect("edit");
    let result = service.plan_remove(
        &registry,
        SkillRemovePlanRequest {
            skill_name: "demo-skill".into(),
            content_hash: None,
            agent_ids: Some(vec!["codex".into()]),
        },
    );
    assert!(matches!(result, Err(AgentDockError::Conflict(_))));
}

#[test]
fn zip_source_finds_nested_skill_candidates() {
    let (tmp, service, _registry, _paths, _db, _backups) = fixture();
    let zip_path = tmp.path().join("skills.zip");
    let file = std::fs::File::create(&zip_path).expect("zip file");
    let mut writer = zip::ZipWriter::new(file);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (path, content) in [
        ("bundle/one/SKILL.md", SKILL_MD),
        (
            "bundle/two/SKILL.md",
            "---\nname: second-skill\ndescription: Another harmless skill.\n---\n\nInstructions.\n",
        ),
        ("bundle/README.md", "not a skill"),
    ] {
        writer.start_file(path, options).expect("start file");
        writer.write_all(content.as_bytes()).expect("write zip");
    }
    writer.finish().expect("finish zip");
    let inspection = service
        .inspect_source(SkillSourceInput::Zip {
            path: zip_path.to_string_lossy().to_string(),
        })
        .expect("inspect zip");
    assert_eq!(inspection.source_kind, "zip");
    let names = inspection
        .candidates
        .iter()
        .map(|candidate| candidate.name.as_str())
        .collect::<Vec<_>>();
    assert!(names.contains(&"demo-skill"));
    assert!(names.contains(&"second-skill"));
    assert!(inspection.candidates.iter().all(|candidate| candidate.valid));
}

#[test]
fn local_install_supports_unicode_and_space_paths() {
    let (tmp, service, registry, _paths, _db, _backups) = fixture();
    let source = tmp.path().join("带 空格").join("demo-skill");
    std::fs::create_dir_all(&source).expect("mkdir");
    std::fs::write(source.join("SKILL.md"), SKILL_MD).expect("write");
    let inspection = service
        .inspect_source(SkillSourceInput::Local {
            path: source.to_string_lossy().to_string(),
        })
        .expect("inspect");
    let plan = service
        .plan_install(
            &registry,
            SkillInstallPlanRequest {
                inspection_id: inspection.inspection_id,
                candidate_ids: vec![inspection.candidates[0].id.clone()],
                agent_ids: vec!["codex".into()],
                scope: agentdock_core::models::Scope::Global,
                workspace: None,
                overwrite: false,
            },
        )
        .expect("plan")
        .remove(0);
    service.execute_install_plan(plan).expect("install");
    assert!(
        tmp.path()
            .join("home")
            .join(".agents")
            .join("skills")
            .join("demo-skill")
            .join("SKILL.md")
            .is_file()
    );
}

fn install_for_check(
    service: &SkillService,
    registry: &AgentRegistry,
    source: &std::path::Path,
    workspace: Option<&std::path::Path>,
) {
    use agentdock_core::models::Scope;
    let inspected = service
        .inspect_source(SkillSourceInput::Local {
            path: source.to_string_lossy().to_string(),
        })
        .unwrap();
    let plan = service
        .plan_install(
            registry,
            SkillInstallPlanRequest {
                inspection_id: inspected.inspection_id,
                candidate_ids: vec![inspected.candidates[0].id.clone()],
                agent_ids: vec!["codex".into()],
                scope: if workspace.is_some() {
                    Scope::Project
                } else {
                    Scope::Global
                },
                workspace: workspace.map(std::path::Path::to_path_buf),
                overwrite: false,
            },
        )
        .unwrap()
        .remove(0);
    service.execute_install_plan(plan).unwrap();
}

#[test]
fn check_copies_compares_verified_library_and_local_candidate_without_writes() {
    use agentdock_skills::updates::CopyStatus;
    let (tmp, service, registry, paths, db, _) = fixture();
    let source = write_demo_skill(&tmp);
    install_for_check(&service, &registry, &source, None);
    let receipt = db.list_skill_installations().unwrap().remove(0);
    let installed = &receipt.target_path;
    let baseline = paths.library_skill_dir(receipt.content_hash.as_ref().unwrap());
    let report = service.check_copies(&registry, None, None).unwrap();
    assert_eq!(report.copies.len(), 1);
    assert_eq!(report.copies[0].status, CopyStatus::Matches);
    assert_eq!(report.copies[0].library_status, CopyStatus::Matches);
    assert!(report.copies[0].local_changes.as_ref().unwrap().files.is_empty());

    std::fs::write(installed.join("本地 备注.txt"), "content never sent to IPC").unwrap();
    std::fs::write(installed.join("SKILL.md"), "local edits").unwrap();
    std::fs::remove_file(installed.join("scripts/run.sh")).unwrap();
    std::fs::write(source.join("SKILL.md"), SKILL_MD.replace("1.2.3", "1.2.4")).unwrap();

    let report = service.check_copies(&registry, None, Some(&source)).unwrap();
    let copy = &report.copies[0];
    assert_eq!(copy.status, CopyStatus::Modified);
    assert_eq!(
        report.candidate.as_ref().unwrap().version.as_deref(),
        Some("1.2.4")
    );
    let local = copy.local_changes.as_ref().unwrap();
    assert_eq!((local.added, local.changed, local.removed), (1, 1, 1));
    assert_eq!(local.files[2].path, "本地 备注.txt");
    let next = copy.candidate_changes.as_ref().unwrap();
    assert_eq!((next.added, next.changed, next.removed), (1, 1, 1));
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("content never sent") && !json.contains("local edits"));
    assert_eq!(
        std::fs::read_to_string(installed.join("SKILL.md")).unwrap(),
        "local edits"
    );
    assert_eq!(
        std::fs::read_to_string(baseline.join("SKILL.md")).unwrap(),
        SKILL_MD
    );
    assert_eq!(
        db.list_skill_installations().unwrap()[0].content_hash,
        receipt.content_hash
    );

    std::fs::write(baseline.join("SKILL.md"), "changed library").unwrap();
    let copy = service
        .check_copies(&registry, None, None)
        .unwrap()
        .copies
        .remove(0);
    assert_eq!(copy.library_status, CopyStatus::Modified);
    assert!(
        copy.local_changes.is_none(),
        "unverified library cannot serve as baseline"
    );
    std::fs::rename(installed, tmp.path().join("moved")).unwrap();
    let copy = service
        .check_copies(&registry, None, None)
        .unwrap()
        .copies
        .remove(0);
    assert_eq!(copy.status, CopyStatus::Missing);
    assert!(copy.current_hash.is_none() && !installed.exists());
}

#[test]
fn check_copies_limits_project_scope_and_rejects_unrelated_or_invalid_sources() {
    let (tmp, service, registry, _, _, _) = fixture();
    let source = write_demo_skill(&tmp);
    let workspace = tmp.path().join("project with spaces");
    std::fs::create_dir_all(&workspace).unwrap();
    install_for_check(&service, &registry, &source, Some(&workspace));
    assert!(
        service
            .check_copies(&registry, None, None)
            .unwrap()
            .copies
            .is_empty()
    );
    assert!(
        service
            .check_copies(&registry, Some(tmp.path()), None)
            .unwrap()
            .copies
            .is_empty()
    );
    let report = service.check_copies(&registry, Some(&workspace), None).unwrap();
    assert_eq!(report.copies.len(), 1);
    assert_eq!(
        report.copies[0].status,
        agentdock_skills::updates::CopyStatus::Matches
    );
    let other = tmp.path().join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("SKILL.md"), SKILL_MD.replace("demo-skill", "other")).unwrap();
    let report = service
        .check_copies(&registry, Some(&workspace), Some(&other))
        .unwrap();
    assert!(report.copies.is_empty());
    for bad in [
        tmp.path().to_owned(),
        tmp.path().join("other/../other"),
        "https://example.invalid".into(),
    ] {
        assert!(
            service
                .check_copies(&registry, Some(&workspace), Some(&bad))
                .is_err()
        );
    }
}

#[test]
fn check_copies_does_not_follow_old_paths_or_hashes_from_untrusted_receipts() {
    use agentdock_core::models::{Scope, SkillInstallPlanMeta, SkillInstallPlanTarget};
    use agentdock_skills::updates::CopyStatus;
    let (tmp, service, registry, _, db, _) = fixture();
    let source = write_demo_skill(&tmp);
    let meta = SkillInstallPlanMeta {
        skill_name: "demo-skill".into(),
        content_hash: "a".repeat(64),
        version_label: None,
        installs: vec![SkillInstallPlanTarget {
            agent_id: "codex".into(),
            scope: Scope::Global,
            workspace: None,
            target_path: source,
        }],
    };
    db.record_skill_installs(&meta, "test", "local", None, None)
        .unwrap();
    let copy = service
        .check_copies(&registry, None, None)
        .unwrap()
        .copies
        .remove(0);
    assert_eq!(copy.status, CopyStatus::Unverified);
    assert!(copy.current_hash.is_none());
    let mut bad_hash = meta;
    bad_hash.content_hash = "../not-a-hash".into();
    bad_hash.installs[0].target_path = tmp.path().join("home/.agents/skills/demo-skill");
    db.record_skill_installs(&bad_hash, "test", "local", None, None)
        .unwrap();
    let report = service.check_copies(&registry, None, None).unwrap();
    assert_eq!(report.copies.len(), 2);
    assert!(
        report
            .copies
            .iter()
            .all(|copy| copy.library_status == CopyStatus::Unverified)
    );
    assert!(!serde_json::to_string(&report).unwrap().contains("../not-a-hash"));
}

#[test]
fn check_copies_counts_all_changes_and_bounds_the_preview() {
    let (tmp, service, registry, _, db, _) = fixture();
    let source = write_demo_skill(&tmp);
    install_for_check(&service, &registry, &source, None);
    let installed = db.list_skill_installations().unwrap().remove(0).target_path;
    for n in 0..104 {
        std::fs::write(installed.join(format!("file-{n:03}.txt")), "small").unwrap();
    }
    let report = service.check_copies(&registry, None, None).unwrap();
    let local = report.copies[0].local_changes.as_ref().unwrap();
    assert_eq!(local.added, 104);
    assert_eq!(local.files.len(), 100);
    assert_eq!(local.files[0].path, "file-000.txt");
}
