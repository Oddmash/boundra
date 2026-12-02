#[path = "dependency-plan.rs"]
mod dependency_plan;
#[path = "file-graph.rs"]
mod file_graph;
#[path = "audit-html.rs"]
mod html;
#[path = "architecture-query.rs"]
pub(crate) mod query;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use boundra_core::{load_project_model, normalize_workspace_path, DomainRootIndex};
use boundra_parser::{collect_imports_with_report, ImportScanReport, ScanOptions};
use boundra_rules::{resolve_import_path_with_context, BoundaryContext};
use serde::{Deserialize, Serialize};

use crate::output::{print_error, print_error_json, CliDiagnostic, OutputFormat};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuditOptions {
    pub(crate) root: PathBuf,
    pub(crate) format: AuditFormat,
    pub(crate) file_cycles: bool,
    pub(crate) dependency_plan: bool,
    pub(crate) apply_dependency_plan: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuditFormat {
    Text,
    Json,
    Html,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct AuditReport {
    domains: Vec<DomainCoverage>,
    edges: Vec<DependencyEdge>,
    meta: AuditMeta,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_cycles: Option<file_graph::FileCycleReport>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct DomainCoverage {
    name: String,
    scanned_file_count: usize,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct DependencyEdge {
    from: String,
    to: String,
    classification: Classification,
    evidence: Vec<ImportEvidence>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Classification {
    DeclaredAndObserved,
    DeclaredOnly,
    ObservedOnly,
}

impl Classification {
    fn label(&self) -> &'static str {
        match self {
            Self::DeclaredAndObserved => "declared_and_observed",
            Self::DeclaredOnly => "declared_only",
            Self::ObservedOnly => "observed_only",
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct ImportEvidence {
    file: String,
    line: usize,
    import: String,
    resolved_path: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum AuditCommand {
    Audit,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct AuditMeta {
    command: AuditCommand,
    scanned_file_count: usize,
    analyzed_domain_count: usize,
    edge_count: usize,
}

fn build_report(scan: &ImportScanReport, context: &BoundaryContext) -> AuditReport {
    let index = DomainRootIndex::new(&context.domain_roots);
    let mut coverage: BTreeMap<_, usize> = context
        .domains
        .keys()
        .map(|name| (name.as_str(), 0))
        .collect();
    for file in &scan.scanned_files {
        if let Some((domain, _)) = index.find(&normalize_workspace_path(file)) {
            if let Some(count) = coverage.get_mut(domain) {
                *count += 1;
            }
        }
    }

    let declared: BTreeSet<_> = context
        .domains
        .iter()
        .flat_map(|(name, manifest)| {
            manifest
                .depends_on
                .iter()
                .map(move |target| (name.as_str(), target.as_str()))
        })
        .collect();
    let mut observed: BTreeMap<(&str, &str), Vec<ImportEvidence>> = BTreeMap::new();
    for record in &scan.imports {
        let source = normalize_workspace_path(&record.source_file);
        let Some((from, _)) = index.find(&source) else {
            continue;
        };
        let Some(target) =
            resolve_import_path_with_context(&record.source_dir, &record.import_path, context)
        else {
            continue;
        };
        let Some((to, _)) = index.find(&target) else {
            continue;
        };
        if from == to {
            continue;
        }
        observed
            .entry((from, to))
            .or_default()
            .push(ImportEvidence {
                file: source,
                line: record.line,
                import: record.import_path.clone(),
                resolved_path: target,
            });
    }

    let keys: BTreeSet<_> = declared.iter().chain(observed.keys()).copied().collect();
    let edges: Vec<_> = keys
        .into_iter()
        .map(|(from, to)| {
            let mut evidence = observed.remove(&(from, to)).unwrap_or_default();
            evidence.sort_unstable();
            let classification = match (declared.contains(&(from, to)), evidence.is_empty()) {
                (true, false) => Classification::DeclaredAndObserved,
                (true, true) => Classification::DeclaredOnly,
                (false, false) => Classification::ObservedOnly,
                (false, true) => unreachable!("edge must be declared or observed"),
            };
            DependencyEdge {
                from: from.to_owned(),
                to: to.to_owned(),
                classification,
                evidence,
            }
        })
        .collect();
    let domains: Vec<_> = coverage
        .into_iter()
        .map(|(name, scanned_file_count)| DomainCoverage {
            name: name.to_owned(),
            scanned_file_count,
        })
        .collect();
    let meta = AuditMeta {
        command: AuditCommand::Audit,
        scanned_file_count: scan.scanned_file_count,
        analyzed_domain_count: domains
            .iter()
            .filter(|domain| domain.scanned_file_count > 0)
            .count(),
        edge_count: edges.len(),
    };
    AuditReport {
        domains,
        edges,
        meta,
        file_cycles: None,
    }
}

struct LoadedAudit {
    report: AuditReport,
    context: BoundaryContext,
    denied: BTreeMap<String, Vec<String>>,
    manifest_file: String,
}

fn load_report(root: &Path, file_cycles: bool) -> Result<AuditReport, (i32, CliDiagnostic)> {
    load_audit(root, file_cycles).map(|audit| audit.report)
}

fn load_audit(root: &Path, file_cycles: bool) -> Result<LoadedAudit, (i32, CliDiagnostic)> {
    let project = load_project_model(root).map_err(|err| {
        (
            2,
            CliDiagnostic::new(
                "PROJECT-001",
                format!("failed to load project: {err}"),
                "fix the reported config or domain manifest and retry",
            )
            .with_context("root", root.display().to_string()),
        )
    })?;
    let scan_options = ScanOptions {
        include_extensions: project.config.check_boundaries.include_extensions,
        ignore: project.config.check_boundaries.ignore,
    };
    let scan = collect_imports_with_report(root, &scan_options).map_err(|err| {
        (
            3,
            CliDiagnostic::new(
                "PROJECT-002",
                format!("failed to scan project: {err}"),
                "check source access and configured scan paths, then retry",
            )
            .with_context("root", root.display().to_string()),
        )
    })?;
    let context = BoundaryContext {
        apps_path: project.config.paths.apps,
        domains_path: project.config.paths.domains,
        packages_path: project.config.paths.packages,
        domains: project.domains,
        domain_roots: project.domain_roots,
        path_aliases: project.path_aliases,
    };
    let mut report = build_report(&scan, &context);
    if file_cycles {
        report.file_cycles = Some(file_graph::analyze(
            &scan,
            &context,
            &scan_options.include_extensions,
            root,
        ));
    }
    Ok(LoadedAudit {
        report,
        context,
        denied: project.config.check_boundaries.deny_domain_dependencies,
        manifest_file: project.config.domain.manifest_file,
    })
}

pub(crate) fn run(options: &AuditOptions) -> i32 {
    let audit = match load_audit(&options.root, options.file_cycles) {
        Ok(audit) => audit,
        Err((code, diagnostic)) => {
            report_error(options, &diagnostic);
            return code;
        }
    };
    if options.dependency_plan {
        let format = if options.format == AuditFormat::Json {
            OutputFormat::Json
        } else {
            OutputFormat::Text
        };
        let result = dependency_plan::run(
            &audit.report,
            &audit.context,
            &audit.denied,
            format,
            options
                .apply_dependency_plan
                .then_some((options.root.as_path(), audit.manifest_file.as_str())),
        );
        if let Err((code, message)) = result {
            report_error(
                options,
                &CliDiagnostic::new(
                    "DEPENDENCY-005",
                    message,
                    "review the plan and retry from the current workspace",
                ),
            );
            return code;
        }
        return 0;
    }
    let report = audit.report;
    match options.format {
        AuditFormat::Html => println!("{}", html::render(&report)),
        AuditFormat::Json => println!(
            "{}",
            serde_json::to_string_pretty(&report).expect("serialize dependency audit")
        ),
        AuditFormat::Text => {
            println!(
                "Dependency audit: {} edges, {} files, {}/{} domains analyzed",
                report.meta.edge_count,
                report.meta.scanned_file_count,
                report.meta.analyzed_domain_count,
                report.domains.len()
            );
            for domain in &report.domains {
                println!(
                    "  {}: {} scanned files",
                    domain.name, domain.scanned_file_count
                );
            }
            for edge in report.edges {
                println!(
                    "{} -> {} [{}]",
                    edge.from,
                    edge.to,
                    edge.classification.label()
                );
                for evidence in edge.evidence {
                    println!(
                        "  {}:{} {} -> {}",
                        evidence.file, evidence.line, evidence.import, evidence.resolved_path
                    );
                }
            }
            if let Some(cycles) = report.file_cycles {
                println!("File cycle groups: {} ({} resolved imports, {} ambiguous, {} unresolved/external)", cycles.groups.len(), cycles.resolved_import_count, cycles.ambiguous_import_count, cycles.unresolved_or_external_import_count);
                for group in cycles.groups {
                    println!("  Cycle group: {}", group.files.join(", "));
                    for edge in group.edges {
                        for evidence in edge.evidence {
                            println!(
                                "    {}:{} {} -> {}",
                                edge.from, evidence.line, evidence.import, edge.to
                            );
                        }
                    }
                }
            }
            println!("Use check-boundaries for enforcement; declared-only edges may be outside scan coverage.");
        }
    }
    0
}

fn report_error(options: &AuditOptions, diagnostic: &CliDiagnostic) {
    match options.format {
        AuditFormat::Text | AuditFormat::Html => print_error(diagnostic),
        AuditFormat::Json => print_error_json("audit", diagnostic),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boundra_core::{DomainManifest, PathAlias, PublicApi};
    use boundra_parser::ImportRecord;

    #[test]
    fn reports_declared_observed_and_drift_with_nested_domains_and_aliases() {
        let domains = [
            ("billing", vec!["order", "shipping"]),
            ("order", vec![]),
            ("shipping", vec![]),
        ]
        .into_iter()
        .map(|(name, dependencies)| {
            (
                name.to_owned(),
                DomainManifest {
                    name: name.to_owned(),
                    public_api: PublicApi::default(),
                    depends_on: dependencies.into_iter().map(str::to_owned).collect(),
                },
            )
        })
        .collect();
        let context = BoundaryContext {
            domains,
            domain_roots: BTreeMap::from([
                ("billing".into(), "domains/commerce/billing".into()),
                ("order".into(), "domains/order".into()),
                ("shipping".into(), "domains/shipping".into()),
            ]),
            path_aliases: vec![PathAlias {
                prefix: "@domains/".into(),
                suffix: String::new(),
                target_prefix: "domains/".into(),
                target_suffix: String::new(),
                target_uses_wildcard: true,
                exact: false,
            }],
            ..BoundaryContext::default()
        };
        let record = |file: &str, dir: &str, line, import: &str| ImportRecord {
            source_file: file.into(),
            source_dir: dir.into(),
            line,
            import_path: import.into(),
        };
        let mut scan = ImportScanReport {
            imports: vec![
                record(
                    "domains/commerce/billing/server/charge.ts",
                    "domains/commerce/billing/server",
                    2,
                    "@domains/order/shared/public",
                ),
                record(
                    "domains/commerce/billing/server/charge.ts",
                    "domains/commerce/billing/server",
                    1,
                    "../../../order/shared/public",
                ),
                record(
                    "domains/order/shared/public.ts",
                    "domains/order/shared",
                    3,
                    "@domains/shipping/shared/public",
                ),
                record(
                    "domains/order/shared/public.ts",
                    "domains/order/shared",
                    4,
                    "./helpers",
                ),
                record(
                    "domains/order/shared/public.ts",
                    "domains/order/shared",
                    5,
                    "zod",
                ),
            ],
            scanned_files: vec![
                "domains/commerce/billing/server/charge.ts".into(),
                "domains/order/shared/public.ts".into(),
                "src/app.ts".into(),
            ],
            scanned_file_count: 3,
        };
        let report = build_report(&scan, &context);
        assert_eq!(report.meta.analyzed_domain_count, 2);
        assert_eq!(report.meta.scanned_file_count, 3);
        assert_eq!(report.edges.len(), 3);
        assert_eq!(
            report.edges[0].classification,
            Classification::DeclaredAndObserved
        );
        assert_eq!(report.edges[0].evidence[0].line, 1);
        assert_eq!(report.edges[0].evidence.len(), 2);
        assert_eq!(report.edges[1].classification, Classification::DeclaredOnly);
        assert_eq!(report.edges[2].classification, Classification::ObservedOnly);
        assert_eq!(report.domains[2].scanned_file_count, 0);
        scan.imports.reverse();
        assert_eq!(report, build_report(&scan, &context));
    }
}
