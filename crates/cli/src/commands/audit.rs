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

use boundra_parser::ImportScanReport;
use boundra_rules::{BoundaryContext, ImportFacts};
use serde::{Deserialize, Serialize};

use crate::analysis::{analyze_workspace_imports, domain_coverage, WorkspaceAnalysis};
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

fn build_report<'a>(
    scan: &ImportScanReport,
    context: &BoundaryContext,
    imports: impl IntoIterator<Item = ImportFacts<'a>>,
) -> AuditReport {
    let coverage = domain_coverage(&scan.scanned_files, context);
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
    for facts in imports {
        let Some(from) = facts.source.domain() else {
            continue;
        };
        let Some(target) = facts.target else {
            continue;
        };
        let Some(to) = target.domain() else {
            continue;
        };
        if from == to {
            continue;
        }
        observed
            .entry((from, to))
            .or_default()
            .push(ImportEvidence {
                file: facts.source.into_path(),
                line: facts.record.line,
                import: facts.record.import_path.clone(),
                resolved_path: target.into_path(),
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
    let domains = context
        .domains
        .keys()
        .map(|name| DomainCoverage {
            name: name.clone(),
            scanned_file_count: coverage.get(name.as_str()).copied().unwrap_or_default(),
        })
        .collect();
    let meta = AuditMeta {
        command: AuditCommand::Audit,
        scanned_file_count: scan.scanned_file_count,
        analyzed_domain_count: coverage.len(),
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
    let analysis = WorkspaceAnalysis::load(root).map_err(|error| {
        error.diagnostic(
            root,
            "fix the reported config or domain manifest and retry",
            "check source access and configured scan paths, then retry",
        )
    })?;
    let imports = analyze_workspace_imports(
        &analysis.scan,
        &analysis.context,
        &analysis.config.include_extensions,
        root,
    );
    let mut report = build_report(&analysis.scan, &analysis.context, imports);
    if file_cycles {
        report.file_cycles = Some(file_graph::analyze(
            &analysis.scan,
            &analysis.context,
            &analysis.config.include_extensions,
            root,
        ));
    }
    Ok(LoadedAudit {
        report,
        context: analysis.context,
        denied: analysis.config.deny_domain_dependencies,
        manifest_file: analysis.manifest_file,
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
        let root = match std::path::absolute(&options.root) {
            Ok(root) => root,
            Err(error) => {
                report_error(
                    options,
                    &CliDiagnostic::new(
                        "PROJECT-001",
                        format!("failed to identify audited workspace: {error}"),
                        "run again from an accessible directory or pass an absolute --root",
                    )
                    .with_context("root", options.root.display().to_string()),
                );
                return 2;
            }
        };
        if let Err((code, message)) = dependency_plan::run(
            &audit.report,
            &audit.context,
            &audit.denied,
            &root,
            format,
            options
                .apply_dependency_plan
                .then_some(audit.manifest_file.as_str()),
        ) {
            report_error(
                options,
                &CliDiagnostic::new(
                    "DEPENDENCY-005",
                    message,
                    "review the plan and retry from the audited workspace",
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
        let report = build_report(
            &scan,
            &context,
            boundra_rules::analyze_imports(&scan.imports, &context),
        );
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
        assert_eq!(
            report,
            build_report(
                &scan,
                &context,
                boundra_rules::analyze_imports(&scan.imports, &context)
            )
        );
    }
}
