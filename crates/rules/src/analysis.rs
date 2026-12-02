use boundra_core::{normalize_workspace_path, DomainRootIndex};
use boundra_parser::ImportRecord;

use crate::{resolve_import_path_with_alias_fallback, BoundaryContext};

/// A lexical workspace path and its deepest manifest-backed owner.
pub struct ImportPath<'a> {
    path: String,
    owner: Option<(&'a str, usize)>,
}

impl<'a> ImportPath<'a> {
    fn new(path: String, index: &DomainRootIndex<'a>) -> Self {
        let owner = index.find(&path).map(|(domain, root)| (domain, root.len()));
        Self { path, owner }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn into_path(self) -> String {
        self.path
    }

    pub fn domain(&self) -> Option<&'a str> {
        self.owner.map(|(domain, _)| domain)
    }

    pub(super) fn owner_root(&self) -> Option<(&'a str, &str)> {
        self.owner.map(|(domain, len)| (domain, &self.path[..len]))
    }
}

/// Source evidence and its lexical target, if the workspace can resolve one.
pub struct ImportFacts<'a> {
    pub record: &'a ImportRecord,
    pub source: ImportPath<'a>,
    pub target: Option<ImportPath<'a>>,
}

pub fn analyze_imports<'a>(
    imports: &'a [ImportRecord],
    context: &'a BoundaryContext,
) -> impl Iterator<Item = ImportFacts<'a>> + 'a {
    analyze_imports_with_alias_fallback(imports, context, |_| None)
}

/// Refine lexical alias targets using workspace information available to the caller.
#[doc(hidden)]
pub fn analyze_imports_with_alias_fallback<'a>(
    imports: &'a [ImportRecord],
    context: &'a BoundaryContext,
    mut fallback: impl FnMut(&str) -> Option<String> + 'a,
) -> impl Iterator<Item = ImportFacts<'a>> + 'a {
    let index = DomainRootIndex::new(&context.domain_roots);
    imports.iter().map(move |record| ImportFacts {
        record,
        source: ImportPath::new(normalize_workspace_path(&record.source_file), &index),
        target: resolve_import_path_with_alias_fallback(
            &record.source_dir,
            &record.import_path,
            context,
            &mut fallback,
        )
        .map(|target| ImportPath::new(target, &index)),
    })
}
