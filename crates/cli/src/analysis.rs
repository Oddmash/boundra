use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};
use std::path::{Component, Path};

use boundra_core::{
    load_project_model, normalize_workspace_path, CheckBoundariesConfig, DomainRootIndex,
};
use boundra_parser::{collect_imports_with_report, ImportScanReport, ScanOptions};
use boundra_rules::{
    analyze_imports_with_alias_fallback, is_public_api_path, BoundaryContext, ImportFacts,
};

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

pub(crate) fn analyze_workspace_imports<'a>(
    scan: &'a ImportScanReport,
    context: &'a BoundaryContext,
    configured_extensions: &'a [String],
    root: &'a Path,
) -> impl Iterator<Item = ImportFacts<'a>> + 'a {
    // Consider unscanned files that a compiler or bundler could prefer to the index.
    let extensions: BTreeSet<_> = configured_extensions
        .iter()
        .map(String::as_str)
        .chain([
            "ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs", "d.ts", "d.mts", "d.cts", "json",
            "node",
        ])
        .collect();
    let mut indexes = BTreeMap::new();
    for file in &scan.scanned_files {
        let (directory, name) = file.rsplit_once('/').unwrap_or(("", file));
        if matches!(name, "index.ts" | "index.tsx" | "index.js" | "index.jsx") {
            indexes
                .entry(directory)
                .and_modify(|index| *index = None)
                .or_insert(Some(file.as_str()));
        }
    }
    let domains = DomainRootIndex::new(&context.domain_roots);
    let mut resolved = BTreeMap::new();
    analyze_imports_with_alias_fallback(&scan.imports, context, move |path| {
        let (&directory, &candidate) = indexes.get_key_value(path)?;
        let candidate = candidate?;
        resolved
            .entry(directory)
            .or_insert_with(|| {
                if domains
                    .find(directory)
                    .is_some_and(|(domain, _)| is_public_api_path(domain, directory, context))
                {
                    return None;
                }
                let prefix = if directory.is_empty() {
                    String::new()
                } else {
                    format!("{directory}/")
                };
                let shadowed = could_shadow_fallback(root, directory)
                    || !root
                        .join(candidate)
                        .symlink_metadata()
                        .is_ok_and(|metadata| metadata.is_file())
                    || could_shadow_fallback(root, &format!("{prefix}package.json"))
                    || extensions.iter().any(|ext| {
                        let index = format!("{prefix}index.{ext}");
                        (index != candidate && could_shadow_fallback(root, &index))
                            || (!directory.is_empty()
                                && could_shadow_fallback(root, &format!("{directory}.{ext}")))
                    });
                (!shadowed).then_some(candidate)
            })
            .map(str::to_owned)
    })
}

pub(crate) fn could_shadow_fallback(root: &Path, candidate: &str) -> bool {
    let mut components = Path::new(candidate).components().peekable();
    let mut path = root.to_path_buf();
    while let Some(component) = components.next() {
        let Component::Normal(name) = component else {
            return false;
        };
        path.push(name);
        match path.symlink_metadata() {
            Ok(metadata) if metadata.file_type().is_symlink() => return true,
            Ok(metadata) if components.peek().is_none() => return metadata.is_file(),
            Ok(metadata) if !metadata.is_dir() => return false,
            Ok(_) => {}
            Err(error) => {
                return !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory);
            }
        }
    }
    false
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
