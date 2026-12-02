use std::fs;
use std::path::PathBuf;

use boundra_core::{find_domain_dependency_cycle, load_project_model};
use serde_json::Value;

use super::manifest_lock::ManifestWriteLock;

use crate::output::{print_error, CliDiagnostic};
use crate::util::display_path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AddDependencyOptions {
    pub(crate) domain: String,
    pub(crate) dependency: String,
    pub(crate) root: PathBuf,
    pub(crate) dry_run: bool,
}

pub(crate) fn run(options: &AddDependencyOptions) -> i32 {
    let _lock = if options.dry_run {
        None
    } else {
        match ManifestWriteLock::acquire_for_command(&options.root) {
            Ok(lock) => Some(lock),
            Err(code) => return code,
        }
    };
    let project = match load_project_model(&options.root) {
        Ok(project) => project,
        Err(err) => {
            print_error(
                &CliDiagnostic::new(
                    "PROJECT-001",
                    format!("failed to load project: {err}"),
                    "fix the reported config or domain manifest and retry",
                )
                .with_context("root", options.root.display().to_string()),
            );
            return 2;
        }
    };

    if options.domain == options.dependency {
        print_error(
            &CliDiagnostic::new(
                "DEPENDENCY-001",
                format!("domain '{}' cannot depend on itself", options.domain),
                "choose a different target domain",
            )
            .with_context("domain", &options.domain),
        );
        return 2;
    }
    if !project.domains.contains_key(&options.domain) {
        print_unknown_domain(&options.domain, &project.domains, "domain");
        return 2;
    }
    if !project.domains.contains_key(&options.dependency) {
        print_unknown_domain(&options.dependency, &project.domains, "dependency");
        return 2;
    }

    let mut proposed_domains = project.domains.clone();
    let source = proposed_domains
        .get_mut(&options.domain)
        .expect("source domain was validated above");
    if !source.depends_on.contains(&options.dependency) {
        source.depends_on.push(options.dependency.clone());
    }
    if let Some(cycle) = find_domain_dependency_cycle(&proposed_domains) {
        print_error(
            &CliDiagnostic::new(
                "DEPENDENCY-003",
                format!(
                    "dependency would create a cycle: {}",
                    cycle.join(" -> ")
                ),
                "remove an existing edge or choose a dependency direction that keeps the graph acyclic",
            )
            .with_context("domain", &options.domain)
            .with_context("dependency", &options.dependency),
        );
        return 2;
    }

    let manifest_path = project
        .domain_root(&options.domain)
        .expect("domain root exists for every loaded domain")
        .join(&project.config.domain.manifest_file);
    let update = prepare_dependency(&manifest_path, &options.dependency).and_then(|content| {
        if let Some(content) = &content {
            if !options.dry_run {
                fs::write(&manifest_path, content)?;
            }
        }
        Ok(content.is_some())
    });
    let changed = match update {
        Ok(changed) => changed,
        Err(err) => {
            print_error(
                &CliDiagnostic::new(
                    "DEPENDENCY-002",
                    format!("failed to update domain dependency: {err}"),
                    "fix the domain manifest and run add-dependency again",
                )
                .with_context("domain", &options.domain)
                .with_context("dependency", &options.dependency),
            );
            return 3;
        }
    };

    if options.dry_run {
        let before = &project.domains[&options.domain].depends_on;
        let after = &proposed_domains[&options.domain].depends_on;
        println!("add-dependency: dry run ({})", display_path(&manifest_path));
        println!("  before dependsOn: {}", serde_json::json!(before));
        println!("  after dependsOn:  {}", serde_json::json!(after));
        return 0;
    }
    let state = if changed { "added" } else { "already declared" };
    println!(
        "add-dependency: OK ({} -> {}, {state})",
        options.domain, options.dependency
    );
    0
}

fn print_unknown_domain(
    name: &str,
    domains: &std::collections::BTreeMap<String, boundra_core::DomainManifest>,
    role: &str,
) {
    let available = domains.keys().cloned().collect::<Vec<_>>().join(", ");
    print_error(
        &CliDiagnostic::new(
            "DOMAIN-004",
            format!("unknown {role} domain '{name}'"),
            format!("run 'boundra create-domain {name}' or choose an existing domain"),
        )
        .with_context("available", available)
        .with_context(role, name),
    );
}

fn prepare_dependency(
    manifest_path: &std::path::Path,
    dependency: &str,
) -> std::io::Result<Option<String>> {
    let content = fs::read_to_string(manifest_path)?;
    let mut manifest: Value = serde_json::from_str(&content).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid JSON in {}: {err}", display_path(manifest_path)),
        )
    })?;
    let manifest_object = manifest.as_object_mut().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "domain manifest must be a JSON object",
        )
    })?;
    let dependencies = manifest_object
        .entry("dependsOn")
        .or_insert_with(|| Value::Array(Vec::new()));
    let dependencies = dependencies.as_array_mut().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "domain manifest dependsOn must be an array",
        )
    })?;

    if dependencies
        .iter()
        .any(|value| value.as_str() == Some(dependency))
    {
        return Ok(None);
    }

    dependencies.push(Value::String(dependency.to_string()));
    let output = serde_json::to_string_pretty(&manifest).expect("failed to serialize manifest");
    Ok(Some(format!("{output}\n")))
}
