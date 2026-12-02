mod analysis;
pub use analysis::{analyze_imports, analyze_imports_with_alias_fallback, ImportFacts, ImportPath};

#[path = "transitive-policy.rs"]
mod transitive_policy;

use std::collections::{BTreeMap, BTreeSet};

use boundra_core::{
    normalize_workspace_path as normalize_path, CheckBoundariesConfig, DomainManifest,
    DomainRootIndex, Layer, PathAlias, PublicApi, RuleCode, Violation,
};
use boundra_parser::ImportRecord;

pub fn check_boundaries(imports: &[ImportRecord]) -> Vec<Violation> {
    check_boundaries_with_context(imports, &BoundaryContext::default())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundaryContext {
    pub apps_path: String,
    pub domains_path: String,
    pub packages_path: String,
    pub domains: BTreeMap<String, DomainManifest>,
    pub domain_roots: BTreeMap<String, String>,
    pub path_aliases: Vec<PathAlias>,
}

impl Default for BoundaryContext {
    fn default() -> Self {
        Self {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::default(),
            path_aliases: Vec::new(),
            domain_roots: BTreeMap::new(),
        }
    }
}

pub fn check_boundaries_with_context(
    imports: &[ImportRecord],
    context: &BoundaryContext,
) -> Vec<Violation> {
    check_boundaries_with_config(imports, context, &CheckBoundariesConfig::default())
}

pub fn check_boundaries_with_config(
    imports: &[ImportRecord],
    context: &BoundaryContext,
    config: &CheckBoundariesConfig,
) -> Vec<Violation> {
    check_analyzed_boundaries(analyze_imports(imports, context), context, config)
}

#[doc(hidden)]
pub fn check_analyzed_boundaries<'a>(
    imports: impl IntoIterator<Item = ImportFacts<'a>>,
    context: &BoundaryContext,
    config: &CheckBoundariesConfig,
) -> Vec<Violation> {
    let mut violations = Vec::new();

    let exceptions: BTreeSet<_> = config
        .additional_rule_exceptions
        .iter()
        .map(|entry| {
            (
                entry.rule.as_str(),
                entry.source_file.as_str(),
                entry.import_path.as_str(),
            )
        })
        .collect();

    let mut observed = (config
        .additional_rules
        .iter()
        .any(|id| id == RuleCode::Br011.as_str())
        && !config.deny_domain_dependencies.is_empty())
    .then(transitive_policy::ObservedDomains::default);

    for facts in imports {
        let record = facts.record;
        let enabled = |rule: RuleCode| {
            config.additional_rules.iter().any(|id| id == rule.as_str())
                && !exceptions.contains(&(
                    rule.as_str(),
                    record.source_file.as_str(),
                    record.import_path.as_str(),
                ))
        };
        let (source_domain, source_layer) =
            domain_and_layer(facts.source.path(), facts.source.owner_root(), context)
                .unwrap_or((String::new(), Layer::Unknown));

        if source_layer == Layer::Shared
            && has_denied_shared_capability(
                &record.import_path,
                facts.target.as_ref().map(|target| target.path()),
                context,
                config,
            )
        {
            violations.push(Violation {
                rule: RuleCode::Br003,
                file: record.source_file.clone(),
                line: record.line,
                import_path: record.import_path.clone(),
                message: "shared layer cannot depend on a capability denied by boundary policy"
                    .to_string(),
                suggestion:
                    "move the dependency to client/server or adjust the shared capability policy"
                        .to_string(),
            });
        }

        let Some(target) = facts.target else {
            continue;
        };
        let (target_domain, target_layer) =
            domain_and_layer(target.path(), target.owner_root(), context)
                .unwrap_or((String::new(), Layer::Unknown));
        let target = target.into_path();

        if let Some(graph) = &mut observed {
            if !source_domain.is_empty()
                && !target_domain.is_empty()
                && source_domain != target_domain
            {
                graph.remember(
                    &source_domain,
                    &target_domain,
                    record,
                    enabled(RuleCode::Br011),
                );
            }
        }

        if config
            .deny_domain_dependencies
            .get(&source_domain)
            .is_some_and(|targets| targets.contains(&target_domain))
        {
            violations.push(Violation {
                rule: RuleCode::Br007,
                file: record.source_file.clone(),
                line: record.line,
                import_path: record.import_path.clone(),
                message: format!("domain '{source_domain}' is prohibited from importing '{target_domain}' by domain policy"),
                suggestion: "remove the prohibited import or revise the approved domain restriction".to_string(),
            });
        }

        let additional_violation = |rule, message: &str, suggestion: &str| Violation {
            rule,
            file: record.source_file.clone(),
            line: record.line,
            import_path: record.import_path.clone(),
            message: message.to_string(),
            suggestion: suggestion.to_string(),
        };
        if enabled(RuleCode::Br008)
            && !source_domain.is_empty()
            && target_domain.is_empty()
            && !is_within_path(&target, &context.packages_path)
            && is_workspace_app_path(&target, context)
        {
            violations.push(additional_violation(
                RuleCode::Br008,
                "domains cannot import the application composition layer",
                "move reusable logic to an owning domain or workspace package",
            ));
        }
        if enabled(RuleCode::Br009)
            && matches!(
                source_layer,
                Layer::Client | Layer::Server | Layer::Shared | Layer::Mcp
            )
            && target_layer == Layer::Tests
        {
            violations.push(additional_violation(
                RuleCode::Br009,
                "domain implementation cannot import domain tests",
                "move reusable implementation into its owning layer",
            ));
        }
        if enabled(RuleCode::Br010)
            && source_domain.is_empty()
            && !target_domain.is_empty()
            && is_within_path(&record.source_file, &context.packages_path)
            && !is_public_api_path(&target_domain, &target, context)
        {
            violations.push(additional_violation(
                RuleCode::Br010,
                "workspace packages cannot import a domain's internal path",
                "use the target domain's declared public API",
            ));
        }

        match (source_layer, target_layer) {
            (Layer::Client, Layer::Server) => violations.push(Violation {
                rule: RuleCode::Br001,
                file: record.source_file.clone(),
                line: record.line,
                import_path: record.import_path.clone(),
                message: "client layer cannot import server layer".to_string(),
                suggestion: "move shared contract to shared layer or call through an API boundary"
                    .to_string(),
            }),
            (Layer::Server, Layer::Client) => violations.push(Violation {
                rule: RuleCode::Br002,
                file: record.source_file.clone(),
                line: record.line,
                import_path: record.import_path.clone(),
                message: "server layer cannot import client layer".to_string(),
                suggestion: "move reusable logic to shared layer and avoid reverse dependency"
                    .to_string(),
            }),
            _ => {}
        }

        if is_cross_domain_internal_import(&source_domain, &target_domain, &target, context) {
            violations.push(Violation {
                rule: RuleCode::Br004,
                file: record.source_file.clone(),
                line: record.line,
                import_path: record.import_path.clone(),
                message: "domains cannot import another domain's internal path".to_string(),
                suggestion: "import from the target domain's public API instead".to_string(),
            });
        }

        if is_undeclared_cross_domain_public_import(
            &source_domain,
            &target_domain,
            &target,
            context,
        ) {
            violations.push(Violation {
                rule: RuleCode::Br006,
                file: record.source_file.clone(),
                line: record.line,
                import_path: record.import_path.clone(),
                message: format!(
                    "domain '{source_domain}' imports undeclared dependency '{target_domain}'"
                ),
                suggestion: format!(
                    "run 'boundra add-dependency {source_domain}/{target_domain}' or remove the import"
                ),
            });
        }

        if is_app_internal_import(
            &record.source_file,
            &source_domain,
            &target_domain,
            &target,
            context,
        ) {
            violations.push(Violation {
                rule: RuleCode::Br005,
                file: record.source_file.clone(),
                line: record.line,
                import_path: record.import_path.clone(),
                message: "apps cannot import a domain's internal path".to_string(),
                suggestion: "import from the target domain's declared public API instead"
                    .to_string(),
            });
        }
    }

    if let Some(graph) = observed {
        graph.report(&config.deny_domain_dependencies, &mut violations);
    }
    violations
}

pub fn check_domain_source_layout(
    files: &[String],
    context: &BoundaryContext,
    config: &CheckBoundariesConfig,
) -> Vec<Violation> {
    let rule = RuleCode::Br012;
    if !config.additional_rules.iter().any(|id| id == rule.as_str()) {
        return Vec::new();
    }

    const EVIDENCE: &str = "<file-layout>";
    let index = DomainRootIndex::new(&context.domain_roots);
    let exceptions: BTreeSet<_> = config
        .additional_rule_exceptions
        .iter()
        .filter(|entry| entry.rule == rule.as_str() && entry.import_path == EVIDENCE)
        .map(|entry| entry.source_file.as_str())
        .collect();
    files
        .iter()
        .filter_map(|file| {
            if exceptions.contains(file.as_str()) {
                return None;
            }
            let normalized = normalize_path(file);
            let (domain, layer) = domain_and_layer(&normalized, index.find(&normalized), context)?;
            (layer == Layer::Unknown && context.domains.contains_key(&domain)).then(|| Violation {
                rule,
                file: file.clone(),
                line: 1,
                import_path: EVIDENCE.to_owned(),
                message: format!("source file belongs to an unknown layer of domain '{domain}'"),
                suggestion: "move the file into client, server, shared, mcp or tests".to_owned(),
            })
        })
        .collect()
}

pub fn resolve_import_path(source_dir: &str, import_path: &str) -> Option<String> {
    resolve_import_path_with_context(source_dir, import_path, &BoundaryContext::default())
}

pub fn resolve_import_path_with_context(
    source_dir: &str,
    import_path: &str,
    context: &BoundaryContext,
) -> Option<String> {
    resolve_import_path_with_alias_fallback(source_dir, import_path, context, |_| None)
}

fn resolve_import_path_with_alias_fallback(
    source_dir: &str,
    import_path: &str,
    context: &BoundaryContext,
    fallback: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    let domains_root = normalize_path(&context.domains_path);
    let normalized_import = normalize_path(import_path);
    if !domains_root.is_empty()
        && (normalized_import == domains_root
            || normalized_import
                .strip_prefix(&domains_root)
                .is_some_and(|suffix| suffix.starts_with('/')))
    {
        return Some(normalized_import);
    }
    if !import_path.starts_with('.') {
        // A workspace-wide domains root has no prefix to distinguish aliases from direct paths.
        return resolve_aliased_import_path(import_path, &context.path_aliases)
            .map(|target| fallback(&target).unwrap_or(target))
            .or_else(|| domains_root.is_empty().then_some(normalized_import));
    }

    // 상대 import는 현재 파일의 디렉터리를 기준으로 workspace 상대 경로로 바꾼다.
    let joined = if source_dir.is_empty() {
        import_path.to_string()
    } else {
        format!("{source_dir}/{import_path}")
    };

    Some(normalize_path(&joined))
}

fn resolve_aliased_import_path(import_path: &str, path_aliases: &[PathAlias]) -> Option<String> {
    for alias in path_aliases {
        let rest = if alias.exact {
            (import_path == alias.prefix).then_some("")
        } else {
            import_path
                .strip_prefix(&alias.prefix)
                .and_then(|rest| rest.strip_suffix(&alias.suffix))
        };
        if let Some(rest) = rest {
            let capture = if alias.target_uses_wildcard { rest } else { "" };
            return Some(normalize_path(&format!(
                "{}{}{}",
                alias.target_prefix, capture, alias.target_suffix
            )));
        }
    }

    None
}

fn parse_domain_path(path: &str, domains_path: &str) -> Option<(String, Layer)> {
    let normalized = normalize_path(path);
    let normalized_root = normalize_path(domains_path);
    let relative = if normalized_root.is_empty() {
        normalized.as_str()
    } else {
        normalized.strip_prefix(&format!("{normalized_root}/"))?
    };
    let mut parts = relative.split('/');

    let domain = parts.next()?.to_string();
    let layer = match parts.next()? {
        "client" => Layer::Client,
        "server" => Layer::Server,
        "shared" => Layer::Shared,
        "mcp" => Layer::Mcp,
        "tests" => Layer::Tests,
        _ => Layer::Unknown,
    };

    Some((domain, layer))
}

fn domain_and_layer(
    normalized: &str,
    discovered: Option<(&str, &str)>,
    context: &BoundaryContext,
) -> Option<(String, Layer)> {
    let (domain, domain_root) = match discovered {
        Some((domain, root)) => (domain.to_string(), root.to_string()),
        None if !context.domain_roots.is_empty() => return None,
        None => {
            let (domain, _) = parse_domain_path(normalized, &context.domains_path)?;
            let root = normalize_path(&format!("{}/{domain}", context.domains_path));
            (domain, root)
        }
    };
    let relative = normalized
        .strip_prefix(&format!("{domain_root}/"))
        .unwrap_or_default();
    let layer = match relative.split('/').next()? {
        "client" => Layer::Client,
        "server" => Layer::Server,
        "shared" => Layer::Shared,
        "mcp" => Layer::Mcp,
        "tests" => Layer::Tests,
        _ => Layer::Unknown,
    };

    if layer != Layer::Unknown || relative.contains('/') {
        return Some((domain, layer));
    }

    let compact_layer = context
        .domains
        .get(&domain)
        .and_then(|manifest| single_public_api_layer(&manifest.public_api))
        .unwrap_or(Layer::Unknown);
    Some((domain, compact_layer))
}

fn single_public_api_layer(public_api: &PublicApi) -> Option<Layer> {
    let layers = [
        (!public_api.client.is_empty(), Layer::Client),
        (!public_api.server.is_empty(), Layer::Server),
        (!public_api.shared.is_empty(), Layer::Shared),
    ];
    let mut declared = layers
        .into_iter()
        .filter_map(|(is_declared, layer)| is_declared.then_some(layer));
    let layer = declared.next()?;
    declared.next().is_none().then_some(layer)
}

fn is_cross_domain_internal_import(
    source_domain: &str,
    target_domain: &str,
    target_path: &str,
    context: &BoundaryContext,
) -> bool {
    if source_domain.is_empty() || target_domain.is_empty() || source_domain == target_domain {
        return false;
    }

    !is_public_api_path(target_domain, target_path, context)
}

fn is_undeclared_cross_domain_public_import(
    source_domain: &str,
    target_domain: &str,
    target_path: &str,
    context: &BoundaryContext,
) -> bool {
    if source_domain.is_empty() || target_domain.is_empty() || source_domain == target_domain {
        return false;
    }
    if !is_public_api_path(target_domain, target_path, context) {
        return false;
    }

    context.domains.get(source_domain).is_some_and(|manifest| {
        !manifest
            .depends_on
            .iter()
            .any(|dependency| dependency == target_domain)
    })
}

fn is_app_internal_import(
    source_file: &str,
    source_domain: &str,
    target_domain: &str,
    target_path: &str,
    context: &BoundaryContext,
) -> bool {
    if !source_domain.is_empty()
        || target_domain.is_empty()
        || !is_within_path(source_file, &context.apps_path)
    {
        return false;
    }

    !is_public_api_path(target_domain, target_path, context)
}

fn is_within_path(path: &str, root: &str) -> bool {
    let normalized_path = normalize_path(path);
    let normalized_root = normalize_path(root).trim_end_matches('/').to_string();

    if normalized_root.is_empty() {
        return true;
    }

    normalized_path == normalized_root
        || normalized_path.starts_with(&format!("{normalized_root}/"))
}

fn has_denied_shared_capability(
    import_path: &str,
    resolved_target: Option<&str>,
    context: &BoundaryContext,
    config: &CheckBoundariesConfig,
) -> bool {
    let denied = &config.policy.shared.deny_capabilities;
    if denied.is_empty() {
        return false;
    }

    if config
        .capabilities
        .external
        .iter()
        .any(|(source, capabilities)| {
            matches_external_capability_source(import_path, source)
                && contains_denied_capability(capabilities, denied)
        })
    {
        return true;
    }

    let Some(target) = resolved_target else {
        return false;
    };

    if let Some(package) = workspace_package_name(target, &context.packages_path) {
        if config
            .capabilities
            .packages
            .get(&package)
            .is_some_and(|capabilities| contains_denied_capability(capabilities, denied))
        {
            return true;
        }
    }

    is_workspace_app_path(target, context)
        && contains_denied_capability(&config.capabilities.apps, denied)
}

fn contains_denied_capability(capabilities: &[String], denied: &[String]) -> bool {
    capabilities
        .iter()
        .any(|capability| denied.iter().any(|blocked| blocked == capability))
}

fn matches_external_capability_source(import_path: &str, source: &str) -> bool {
    let normalized_import = import_path.replace('\\', "/");
    if let Some(prefix) = source.strip_suffix('*') {
        return normalized_import.starts_with(prefix);
    }
    normalized_import == source || normalized_import.starts_with(&format!("{source}/"))
}

fn workspace_package_name(path: &str, packages_path: &str) -> Option<String> {
    let normalized_path = normalize_path(path);
    let normalized_root = normalize_path(packages_path)
        .trim_end_matches('/')
        .to_string();
    let relative = if normalized_root.is_empty() {
        normalized_path.as_str()
    } else {
        normalized_path.strip_prefix(&format!("{normalized_root}/"))?
    };
    let package = relative.split('/').next()?;
    (!package.is_empty()).then(|| package.to_string())
}

fn is_workspace_app_path(path: &str, context: &BoundaryContext) -> bool {
    if normalize_path(&context.apps_path).is_empty() {
        return !is_within_path(path, &context.domains_path)
            && !is_within_path(path, &context.packages_path);
    }

    is_within_path(path, &context.apps_path)
}

pub fn is_public_api_path(domain: &str, target_path: &str, context: &BoundaryContext) -> bool {
    let normalized_path = normalize_path(target_path);
    let normalized = strip_ts_like_extension(&normalized_path);

    if let Some(manifest) = context.domains.get(domain) {
        let domain_root = context
            .domain_roots
            .get(domain)
            .cloned()
            .unwrap_or_else(|| format!("{}/{domain}", context.domains_path));
        return manifest
            .public_api
            .all_paths()
            .any(|public_path| normalized == normalize_public_api_path(&domain_root, public_path));
    }

    normalized == normalize_path(&format!("{}/{domain}/shared/public", context.domains_path))
}

fn normalize_public_api_path(domain_root: &str, public_path: &str) -> String {
    let relative = public_path.strip_prefix("./").unwrap_or(public_path);
    let normalized = normalize_path(&format!("{domain_root}/{relative}"));
    strip_ts_like_extension(&normalized).to_string()
}

fn strip_ts_like_extension(path: &str) -> &str {
    for extension in [".ts", ".tsx", ".js", ".jsx", ".svelte"] {
        if let Some(stripped) = path.strip_suffix(extension) {
            return stripped;
        }
    }

    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use boundra_core::{CheckBoundariesConfig, DomainManifest, PublicApi};
    use boundra_parser::ImportRecord;

    #[test]
    fn additional_rules_are_opt_in_and_preserve_allowed_imports() {
        let context = BoundaryContext::default();
        let record = |file: &str, dir: &str, import: &str| ImportRecord {
            source_file: file.into(),
            source_dir: dir.into(),
            line: 1,
            import_path: import.into(),
        };
        let imports = vec![
            record(
                "domains/order/server/checkout.ts",
                "domains/order/server",
                "../../../apps/web/main",
            ),
            record(
                "domains/order/server/checkout.ts",
                "domains/order/server",
                "../tests/fixture",
            ),
            record(
                "packages/util/index.ts",
                "packages/util",
                "../../domains/order/server/private",
            ),
        ];
        assert!(check_boundaries_with_context(&imports, &context).is_empty());
        let config = CheckBoundariesConfig {
            additional_rules: vec!["BR-008".into(), "BR-009".into(), "BR-010".into()],
            ..CheckBoundariesConfig::default()
        };
        let violations = check_boundaries_with_config(&imports, &context, &config);
        assert_eq!(
            violations.iter().map(|v| v.rule).collect::<Vec<_>>(),
            vec![RuleCode::Br008, RuleCode::Br009, RuleCode::Br010]
        );
        let allowed = vec![
            record(
                "domains/order/server/checkout.ts",
                "domains/order/server",
                "../../../packages/util/index",
            ),
            record(
                "domains/order/tests/fixture.ts",
                "domains/order/tests",
                "../server/checkout",
            ),
            record(
                "packages/util/index.ts",
                "packages/util",
                "../../domains/order/shared/public",
            ),
        ];
        assert!(check_boundaries_with_config(&allowed, &context, &config).is_empty());
    }

    #[test]
    fn detects_br_001() {
        let imports = vec![ImportRecord {
            source_file: "domains/order/client/use-order.ts".to_string(),
            source_dir: "domains/order/client".to_string(),
            line: 3,
            import_path: "../server/order-service".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br001);
    }

    #[test]
    fn detects_br_002() {
        let imports = vec![ImportRecord {
            source_file: "domains/order/server/order-service.ts".to_string(),
            source_dir: "domains/order/server".to_string(),
            line: 1,
            import_path: "../client/ui".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br002);
    }

    #[test]
    fn detects_br_003_for_shared_ui_dependency() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "react".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn detects_br_003_for_shared_db_dependency() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 2,
            import_path: "@prisma/client".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn detects_br_003_for_shared_workspace_infra_dependency() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 3,
            import_path: "../../../packages/ui/button".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn allows_shared_pure_dependency() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "zod".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert!(violations.is_empty());
    }

    #[test]
    fn configurable_br_003_blocks_custom_external_capability() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "drizzle-orm".to_string(),
        }];
        let mut config = CheckBoundariesConfig::default();
        config
            .capabilities
            .external
            .insert("drizzle-orm".to_string(), vec!["database".to_string()]);

        let violations =
            check_boundaries_with_config(&imports, &BoundaryContext::default(), &config);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn configurable_br_003_blocks_custom_workspace_package_capability() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "../../../packages/persistence/client".to_string(),
        }];
        let mut config = CheckBoundariesConfig::default();
        config
            .capabilities
            .packages
            .insert("persistence".to_string(), vec!["database".to_string()]);

        let violations =
            check_boundaries_with_config(&imports, &BoundaryContext::default(), &config);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn configurable_br_003_can_relax_shared_policy() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "react".to_string(),
        }];
        let mut config = CheckBoundariesConfig::default();
        config.policy.shared.deny_capabilities =
            vec!["database".to_string(), "runtime".to_string()];

        let violations =
            check_boundaries_with_config(&imports, &BoundaryContext::default(), &config);
        assert!(violations.is_empty());
    }

    #[test]
    fn configurable_br_003_can_disable_a_default_source() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "react".to_string(),
        }];
        let mut config = CheckBoundariesConfig::default();
        config
            .capabilities
            .external
            .insert("react".to_string(), Vec::new());

        let violations =
            check_boundaries_with_config(&imports, &BoundaryContext::default(), &config);
        assert!(violations.is_empty());
    }

    #[test]
    fn allows_shared_to_same_domain_shared_import() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/public.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "./schema".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert!(violations.is_empty());
    }

    #[test]
    fn root_app_path_does_not_treat_domain_sources_as_app_runtime() {
        let imports = vec![
            ImportRecord {
                source_file: "domains/auth/shared/contract.ts".to_string(),
                source_dir: "domains/auth/shared".to_string(),
                line: 1,
                import_path: "boundra".to_string(),
            },
            ImportRecord {
                source_file: "domains/auth/shared/contract.ts".to_string(),
                source_dir: "domains/auth/shared".to_string(),
                line: 2,
                import_path: "zod".to_string(),
            },
        ];
        let context = BoundaryContext {
            apps_path: ".".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::new(),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert!(violations.is_empty());
    }

    #[test]
    fn root_app_path_still_blocks_explicit_shared_runtime_dependencies() {
        let imports = vec![ImportRecord {
            source_file: "domains/auth/shared/contract.ts".to_string(),
            source_dir: "domains/auth/shared".to_string(),
            line: 1,
            import_path: "react".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: ".".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::new(),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn detects_br_004_for_cross_domain_internal_import() {
        let imports = vec![ImportRecord {
            source_file: "domains/order/server/checkout.ts".to_string(),
            source_dir: "domains/order/server".to_string(),
            line: 5,
            import_path: "../../product/server/internal/stock".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br004);
    }

    #[test]
    fn allows_cross_domain_shared_public_import() {
        let imports = vec![ImportRecord {
            source_file: "domains/product/client/list.ts".to_string(),
            source_dir: "domains/product/client".to_string(),
            line: 1,
            import_path: "../../auth/shared/public".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert!(violations.is_empty());
    }

    #[test]
    fn allows_declared_cross_domain_public_api_import() {
        let imports = vec![ImportRecord {
            source_file: "domains/order/server/checkout.ts".to_string(),
            source_dir: "domains/order/server".to_string(),
            line: 1,
            import_path: "../../billing/server/public".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([
                (
                    "billing".to_string(),
                    DomainManifest {
                        name: "billing".to_string(),
                        public_api: PublicApi {
                            client: Vec::new(),
                            server: vec!["./server/public.ts".to_string()],
                            shared: Vec::new(),
                        },
                        depends_on: Vec::new(),
                    },
                ),
                (
                    "order".to_string(),
                    DomainManifest {
                        name: "order".to_string(),
                        public_api: PublicApi {
                            client: Vec::new(),
                            server: Vec::new(),
                            shared: Vec::new(),
                        },
                        depends_on: vec!["billing".to_string()],
                    },
                ),
            ]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert!(violations.is_empty());
    }

    #[test]
    fn detects_br_006_for_undeclared_cross_domain_public_api_import() {
        let imports = vec![ImportRecord {
            source_file: "domains/order/server/checkout.ts".to_string(),
            source_dir: "domains/order/server".to_string(),
            line: 1,
            import_path: "../../billing/server/public".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([
                (
                    "billing".to_string(),
                    DomainManifest {
                        name: "billing".to_string(),
                        public_api: PublicApi {
                            client: Vec::new(),
                            server: vec!["./server/public.ts".to_string()],
                            shared: Vec::new(),
                        },
                        depends_on: Vec::new(),
                    },
                ),
                (
                    "order".to_string(),
                    DomainManifest {
                        name: "order".to_string(),
                        public_api: PublicApi {
                            client: Vec::new(),
                            server: Vec::new(),
                            shared: Vec::new(),
                        },
                        depends_on: Vec::new(),
                    },
                ),
            ]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br006);
    }

    #[test]
    fn allows_same_domain_internal_import() {
        let imports = vec![ImportRecord {
            source_file: "domains/order/server/checkout.ts".to_string(),
            source_dir: "domains/order/server".to_string(),
            line: 2,
            import_path: "./internal/stock".to_string(),
        }];

        let violations = check_boundaries(&imports);
        assert!(violations.is_empty());
    }

    #[test]
    fn detects_alias_resolved_boundary_violation() {
        let imports = vec![ImportRecord {
            source_file: "domains/order/client/use-order.ts".to_string(),
            source_dir: "domains/order/client".to_string(),
            line: 1,
            import_path: "@domains/order/server/checkout".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::new(),
            domain_roots: BTreeMap::new(),
            path_aliases: vec![PathAlias {
                prefix: "@domains/".to_string(),
                suffix: String::new(),
                target_prefix: "domains/".to_string(),
                target_suffix: String::new(),
                target_uses_wildcard: true,
                exact: false,
            }],
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br001);
    }

    #[test]
    fn applies_rules_using_the_deepest_discovered_root() {
        let imports = vec![
            ImportRecord {
                source_file: "domains/order/group/item/client/view.ts".to_string(),
                source_dir: "domains/order/group/item/client".to_string(),
                line: 1,
                import_path: "../server/service".to_string(),
            },
            ImportRecord {
                source_file: "domains/order-extra/client/view.ts".to_string(),
                source_dir: "domains/order-extra/client".to_string(),
                line: 1,
                import_path: "../server/service".to_string(),
            },
        ];
        let context = BoundaryContext {
            domain_roots: BTreeMap::from([
                ("order".to_string(), "domains/order".to_string()),
                ("item".to_string(), "domains/order/group/item".to_string()),
            ]),
            ..BoundaryContext::default()
        };
        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br001);
        assert_eq!(
            violations[0].file,
            "domains/order/group/item/client/view.ts"
        );
    }

    #[test]
    fn detects_boundaries_under_a_configured_domain_root() {
        let imports = vec![ImportRecord {
            source_file: "src/lib/domains/order/client/use-order.svelte".to_string(),
            source_dir: "src/lib/domains/order/client".to_string(),
            line: 2,
            import_path: "../server/checkout".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "src/routes".to_string(),
            domains_path: "src/lib/domains".to_string(),
            packages_path: "src/lib/packages".to_string(),
            domains: BTreeMap::new(),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br001);
    }

    #[test]
    fn detects_shared_runtime_packages_under_a_configured_package_root() {
        let imports = vec![ImportRecord {
            source_file: "src/lib/domains/auth/shared/public.ts".to_string(),
            source_dir: "src/lib/domains/auth/shared".to_string(),
            line: 1,
            import_path: "@workspace/ui/button".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "src/routes".to_string(),
            domains_path: "src/lib/domains".to_string(),
            packages_path: "src/lib/packages".to_string(),
            domains: BTreeMap::new(),
            domain_roots: BTreeMap::new(),
            path_aliases: vec![PathAlias {
                prefix: "@workspace/".to_string(),
                suffix: String::new(),
                target_prefix: "src/lib/packages/".to_string(),
                target_suffix: String::new(),
                target_uses_wildcard: true,
                exact: false,
            }],
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn detects_br_005_for_app_to_domain_internal_import() {
        let imports = vec![ImportRecord {
            source_file: "apps/web/src/checkout.ts".to_string(),
            source_dir: "apps/web/src".to_string(),
            line: 4,
            import_path: "../../../domains/order/server/internal/checkout".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([(
                "order".to_string(),
                DomainManifest {
                    name: "order".to_string(),
                    public_api: PublicApi {
                        client: vec!["./client/public.ts".to_string()],
                        server: vec!["./server/public.ts".to_string()],
                        shared: vec!["./shared/public.ts".to_string()],
                    },
                    depends_on: Vec::new(),
                },
            )]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br005);
    }

    #[test]
    fn allows_app_to_domain_declared_public_api_import() {
        let imports = vec![ImportRecord {
            source_file: "frontend/web/src/checkout.ts".to_string(),
            source_dir: "frontend/web/src".to_string(),
            line: 1,
            import_path: "../../../domains/order/client/public".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "frontend".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([(
                "order".to_string(),
                DomainManifest {
                    name: "order".to_string(),
                    public_api: PublicApi {
                        client: vec!["./client/public.ts".to_string()],
                        server: Vec::new(),
                        shared: Vec::new(),
                    },
                    depends_on: Vec::new(),
                },
            )]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert!(violations.is_empty());
    }

    #[test]
    fn detects_root_app_without_treating_domain_sources_as_apps() {
        let imports = vec![
            ImportRecord {
                source_file: "src/main.ts".to_string(),
                source_dir: "src".to_string(),
                line: 1,
                import_path: "../domains/order/server/internal/checkout".to_string(),
            },
            ImportRecord {
                source_file: "domains/order/server/service.ts".to_string(),
                source_dir: "domains/order/server".to_string(),
                line: 1,
                import_path: "./internal/checkout".to_string(),
            },
        ];
        let context = BoundaryContext {
            apps_path: ".".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([(
                "order".to_string(),
                DomainManifest {
                    name: "order".to_string(),
                    public_api: PublicApi {
                        client: Vec::new(),
                        server: Vec::new(),
                        shared: Vec::new(),
                    },
                    depends_on: Vec::new(),
                },
            )]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br005);
        assert_eq!(violations[0].file, "src/main.ts");
    }

    #[test]
    fn enforces_shared_purity_for_compact_single_layer_domain() {
        let imports = vec![ImportRecord {
            source_file: "domains/appearance-guidance/public.ts".to_string(),
            source_dir: "domains/appearance-guidance".to_string(),
            line: 1,
            import_path: "react".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([(
                "appearance-guidance".to_string(),
                DomainManifest {
                    name: "appearance-guidance".to_string(),
                    public_api: PublicApi {
                        client: Vec::new(),
                        server: Vec::new(),
                        shared: vec!["./public.ts".to_string()],
                    },
                    depends_on: Vec::new(),
                },
            )]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br003);
    }

    #[test]
    fn enforces_client_to_server_rule_for_compact_single_layer_domain() {
        let imports = vec![ImportRecord {
            source_file: "domains/comparison/storage.ts".to_string(),
            source_dir: "domains/comparison".to_string(),
            line: 1,
            import_path: "../analysis/server/public".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([
                (
                    "comparison".to_string(),
                    DomainManifest {
                        name: "comparison".to_string(),
                        public_api: PublicApi {
                            client: vec!["./public.ts".to_string()],
                            server: Vec::new(),
                            shared: Vec::new(),
                        },
                        depends_on: vec!["analysis".to_string()],
                    },
                ),
                (
                    "analysis".to_string(),
                    DomainManifest {
                        name: "analysis".to_string(),
                        public_api: PublicApi {
                            client: Vec::new(),
                            server: vec!["./server/public.ts".to_string()],
                            shared: Vec::new(),
                        },
                        depends_on: Vec::new(),
                    },
                ),
            ]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, RuleCode::Br001);
    }

    #[test]
    fn does_not_infer_compact_layer_for_nested_root_directory() {
        let imports = vec![ImportRecord {
            source_file: "domains/appearance-guidance/internal/helper.ts".to_string(),
            source_dir: "domains/appearance-guidance/internal".to_string(),
            line: 1,
            import_path: "react".to_string(),
        }];
        let context = BoundaryContext {
            apps_path: "apps".to_string(),
            domains_path: "domains".to_string(),
            packages_path: "packages".to_string(),
            domains: BTreeMap::from([(
                "appearance-guidance".to_string(),
                DomainManifest {
                    name: "appearance-guidance".to_string(),
                    public_api: PublicApi {
                        client: Vec::new(),
                        server: Vec::new(),
                        shared: vec!["./public.ts".to_string()],
                    },
                    depends_on: Vec::new(),
                },
            )]),
            domain_roots: BTreeMap::new(),
            path_aliases: Vec::new(),
        };

        let violations = check_boundaries_with_context(&imports, &context);
        assert!(violations.is_empty());
    }
}
