use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use boundra_core::{
    load_project_model, normalize_workspace_path, CheckBoundariesConfig, DomainRootIndex,
};
use boundra_parser::{collect_imports_with_report, ImportScanReport, ScanOptions};
use boundra_rules::BoundaryContext;

use crate::output::CliDiagnostic;

pub(crate) struct WorkspaceAnalysis {
    pub(crate) scan: ImportScanReport,
    pub(crate) context: BoundaryContext,
    pub(crate) config: CheckBoundariesConfig,
    pub(crate) manifest_file: String,
}

impl WorkspaceAnalysis {
    pub(crate) fn load(root: &Path) -> Result<Self, AnalysisError> {
        let project = load_project_model(root).map_err(AnalysisError::Load)?;
        let config = project.config.check_boundaries;
        let scan = collect_imports_with_report(
            root,
            &ScanOptions {
                include_extensions: config.include_extensions.clone(),
                ignore: config.ignore.clone(),
            },
        )
        .map_err(AnalysisError::Scan)?;
        Ok(Self {
            scan,
            context: BoundaryContext {
                apps_path: project.config.paths.apps,
                domains_path: project.config.paths.domains,
                packages_path: project.config.paths.packages,
                domains: project.domains,
                domain_roots: project.domain_roots,
                path_aliases: project.path_aliases,
            },
            config,
            manifest_file: project.config.domain.manifest_file,
        })
    }
}

pub(crate) fn domain_coverage<'a>(
    files: &[String],
    context: &'a BoundaryContext,
) -> BTreeMap<&'a str, usize> {
    let index = DomainRootIndex::new(&context.domain_roots);
    let mut counts = BTreeMap::new();
    for file in files {
        if let Some((domain, _)) = index.find(&normalize_workspace_path(file)) {
            *counts.entry(domain).or_insert(0) += 1;
        }
    }
    counts
}

pub(crate) enum AnalysisError {
    Load(io::Error),
    Scan(io::Error),
}

impl AnalysisError {
    pub(crate) fn diagnostic(
        self,
        root: &Path,
        load_suggestion: &str,
        scan_suggestion: &str,
    ) -> (i32, CliDiagnostic) {
        let (exit, diagnostic) = match self {
            Self::Load(err) => (
                2,
                CliDiagnostic::new(
                    "PROJECT-001",
                    format!("failed to load project: {err}"),
                    load_suggestion,
                ),
            ),
            Self::Scan(err) => (
                3,
                CliDiagnostic::new(
                    "PROJECT-002",
                    format!("failed to scan project: {err}"),
                    scan_suggestion,
                ),
            ),
        };
        (
            exit,
            diagnostic.with_context("root", root.display().to_string()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_counts_deepest_domain_and_excludes_prefix_matches() {
        let context = BoundaryContext {
            domain_roots: BTreeMap::from([
                ("order".into(), "domains/order".into()),
                ("invoice".into(), "domains/order/nested/invoice".into()),
            ]),
            ..BoundaryContext::default()
        };
        let files = [
            "domains/order/nested/invoice/shared/public.ts",
            "domains\\order\\nested\\invoice\\server\\handler.ts",
            "domains/order-extra/shared/public.ts",
            "domains/order/client/view.ts",
        ]
        .map(String::from);
        assert_eq!(
            domain_coverage(&files, &context),
            BTreeMap::from([("invoice", 2), ("order", 1)])
        );
    }
}
