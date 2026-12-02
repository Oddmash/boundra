use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const DEFAULT_BOUNDARY_IGNORE_PATTERNS: &[&str] = &[
    "**/node_modules/**",
    "**/.next/**",
    "**/.turbo/**",
    "**/.claude/worktrees/**",
    "**/dist/**",
    "**/build/**",
    "**/coverage/**",
    "**/target/**",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleCode {
    Br001,
    Br002,
    Br003,
    Br004,
    Br005,
    Br006,
    Br007,
    Br008,
    Br009,
    Br010,
    Br011,
    Br012,
}

impl RuleCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Br001 => "BR-001",
            Self::Br002 => "BR-002",
            Self::Br003 => "BR-003",
            Self::Br004 => "BR-004",
            Self::Br005 => "BR-005",
            Self::Br006 => "BR-006",
            Self::Br007 => "BR-007",
            Self::Br008 => "BR-008",
            Self::Br009 => "BR-009",
            Self::Br010 => "BR-010",
            Self::Br011 => "BR-011",
            Self::Br012 => "BR-012",
        }
    }
}

impl Display for RuleCode {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub rule: RuleCode,
    pub file: String,
    pub line: usize,
    pub import_path: String,
    pub message: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Client,
    Server,
    Shared,
    Mcp,
    Tests,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectModel {
    pub root: PathBuf,
    pub config: BoundraConfig,
    pub domains: BTreeMap<String, DomainManifest>,
    pub domain_roots: BTreeMap<String, String>,
    pub path_aliases: Vec<PathAlias>,
}

impl ProjectModel {
    pub fn domain_root(&self, name: &str) -> Option<PathBuf> {
        self.domain_roots
            .get(name)
            .map(|relative| self.root.join(relative))
    }
}

pub struct DomainRootIndex<'a> {
    by_root: BTreeMap<String, &'a str>,
}

impl<'a> DomainRootIndex<'a> {
    pub fn new(domain_roots: &'a BTreeMap<String, String>) -> Self {
        Self {
            by_root: domain_roots
                .iter()
                .map(|(domain, root)| (normalize_workspace_path(root), domain.as_str()))
                .collect(),
        }
    }

    pub fn find<'path>(&self, normalized_path: &'path str) -> Option<(&'a str, &'path str)> {
        if self.by_root.is_empty() {
            return None;
        }
        let mut candidate = normalized_path;
        loop {
            if let Some(&domain) = self.by_root.get(candidate) {
                return Some((domain, candidate));
            }
            if candidate.is_empty() {
                return None;
            }
            candidate = candidate.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }
}

pub fn normalize_workspace_path(input: &str) -> String {
    let mut stack = Vec::new();
    let replaced = input.replace('\\', "/");
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            value => stack.push(value),
        }
    }
    stack.join("/")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundraConfig {
    pub project: ProjectConfig,
    pub paths: ProjectPaths,
    pub domain: DomainDefaults,
    pub check_boundaries: CheckBoundariesConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectConfig {
    pub workspace_root: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPaths {
    pub apps: String,
    pub domains: String,
    pub packages: String,
    pub crates: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainDefaults {
    pub manifest_file: String,
    pub public_api: PublicApi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainManifest {
    pub name: String,
    pub public_api: PublicApi,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicApi {
    pub client: Vec<String>,
    pub server: Vec<String>,
    pub shared: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckBoundariesConfig {
    pub include_extensions: Vec<String>,
    pub ignore: Vec<String>,
    pub capabilities: CapabilityConfig,
    pub policy: BoundaryPolicyConfig,
    pub deny_domain_dependencies: BTreeMap<String, Vec<String>>,
    pub additional_rules: Vec<String>,
    pub additional_rule_severity: BTreeMap<String, RuleSeverity>,
    pub additional_rule_exceptions: Vec<RuleException>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleException {
    pub rule: String,
    pub source_file: String,
    pub import_path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityConfig {
    pub external: BTreeMap<String, Vec<String>>,
    pub packages: BTreeMap<String, Vec<String>>,
    pub apps: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoundaryPolicyConfig {
    pub shared: LayerCapabilityPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerCapabilityPolicy {
    pub deny_capabilities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathAlias {
    pub prefix: String,
    pub suffix: String,
    pub target_prefix: String,
    pub target_suffix: String,
    pub target_uses_wildcard: bool,
    pub exact: bool,
}

impl PublicApi {
    pub fn all_paths(&self) -> impl Iterator<Item = &str> {
        self.client
            .iter()
            .chain(self.server.iter())
            .chain(self.shared.iter())
            .map(String::as_str)
    }
}

impl Default for BoundraConfig {
    fn default() -> Self {
        Self {
            project: ProjectConfig {
                workspace_root: ".".to_string(),
            },
            paths: ProjectPaths {
                apps: "apps".to_string(),
                domains: "domains".to_string(),
                packages: "packages".to_string(),
                crates: "crates".to_string(),
            },
            domain: DomainDefaults {
                manifest_file: "domain.json".to_string(),
                public_api: PublicApi::default(),
            },
            check_boundaries: CheckBoundariesConfig::default(),
        }
    }
}

impl Default for CheckBoundariesConfig {
    fn default() -> Self {
        Self {
            include_extensions: vec![
                "ts".to_string(),
                "tsx".to_string(),
                "js".to_string(),
                "jsx".to_string(),
                "svelte".to_string(),
            ],
            ignore: DEFAULT_BOUNDARY_IGNORE_PATTERNS
                .iter()
                .map(|pattern| (*pattern).to_string())
                .collect(),
            capabilities: CapabilityConfig::default(),
            policy: BoundaryPolicyConfig::default(),
            deny_domain_dependencies: BTreeMap::new(),
            additional_rules: Vec::new(),
            additional_rule_severity: BTreeMap::new(),
            additional_rule_exceptions: Vec::new(),
        }
    }
}

impl Default for CapabilityConfig {
    fn default() -> Self {
        Self {
            external: BTreeMap::from([
                ("react".to_string(), vec!["ui".to_string()]),
                ("react-dom".to_string(), vec!["ui".to_string()]),
                (
                    "next".to_string(),
                    vec!["ui".to_string(), "runtime".to_string()],
                ),
                ("@prisma/client".to_string(), vec!["database".to_string()]),
                ("fs".to_string(), vec!["runtime".to_string()]),
                ("path".to_string(), vec!["runtime".to_string()]),
                ("crypto".to_string(), vec!["runtime".to_string()]),
                ("child_process".to_string(), vec!["runtime".to_string()]),
                ("stream".to_string(), vec!["runtime".to_string()]),
                ("http".to_string(), vec!["runtime".to_string()]),
                ("https".to_string(), vec!["runtime".to_string()]),
                ("os".to_string(), vec!["runtime".to_string()]),
                ("process".to_string(), vec!["runtime".to_string()]),
                ("node:*".to_string(), vec!["runtime".to_string()]),
            ]),
            packages: BTreeMap::from([
                ("ui".to_string(), vec!["ui".to_string()]),
                ("db".to_string(), vec!["database".to_string()]),
                ("infra".to_string(), vec!["runtime".to_string()]),
            ]),
            apps: vec!["runtime".to_string()],
        }
    }
}

impl Default for LayerCapabilityPolicy {
    fn default() -> Self {
        Self {
            deny_capabilities: vec![
                "ui".to_string(),
                "database".to_string(),
                "runtime".to_string(),
            ],
        }
    }
}

impl Default for PublicApi {
    fn default() -> Self {
        Self {
            client: vec!["./client/public.ts".to_string()],
            server: vec!["./server/public.ts".to_string()],
            shared: vec!["./shared/public.ts".to_string()],
        }
    }
}

pub fn load_project_model(root: &Path) -> io::Result<ProjectModel> {
    let config = load_config(root)?;
    validate_config(root, &config)?;
    let (domains, domain_roots) = load_domain_manifests(root, &config)?;
    for (source, targets) in &config.check_boundaries.deny_domain_dependencies {
        if !domains.contains_key(source) {
            return invalid_data(format!(
                "denyDomainDependencies: unknown source domain '{source}'"
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for target in targets {
            if source == target || !domains.contains_key(target) || !seen.insert(target) {
                return invalid_data(format!(
                    "denyDomainDependencies: invalid or duplicate target '{target}' for '{source}'"
                ));
            }
        }
    }
    let path_aliases = load_path_aliases(root)?;

    Ok(ProjectModel {
        root: root.to_path_buf(),
        config,
        domains,
        domain_roots,
        path_aliases,
    })
}

pub fn load_config(root: &Path) -> io::Result<BoundraConfig> {
    let config_path = root.join("boundra.config.json");
    if !config_path.exists() {
        return Ok(BoundraConfig::default());
    }

    let content = fs::read_to_string(&config_path)?;
    let raw = parse_json_file::<RawBoundraConfig>(&config_path, &content)?;

    Ok(raw.into_config())
}

fn validate_config(root: &Path, config: &BoundraConfig) -> io::Result<()> {
    validate_relative_path("project.workspaceRoot", &config.project.workspace_root)?;
    validate_relative_path("paths.apps", &config.paths.apps)?;
    validate_relative_path("paths.domains", &config.paths.domains)?;
    validate_relative_path("paths.packages", &config.paths.packages)?;
    validate_relative_path("paths.crates", &config.paths.crates)?;

    if !root.join(&config.paths.domains).exists() {
        return invalid_data(format!(
            "paths.domains does not exist: {}",
            config.paths.domains
        ));
    }

    if config.domain.manifest_file.is_empty() || config.domain.manifest_file.contains('/') {
        return invalid_data("domain.manifestFile must be a file name");
    }

    for public_path in config.domain.public_api.all_paths() {
        validate_public_api_path(public_path)?;
    }

    if config.check_boundaries.include_extensions.is_empty() {
        return invalid_data("checkBoundaries.includeExtensions must not be empty");
    }

    let mut additional = std::collections::BTreeSet::new();
    for rule in &config.check_boundaries.additional_rules {
        if !matches!(
            rule.as_str(),
            "BR-008" | "BR-009" | "BR-010" | "BR-011" | "BR-012"
        ) || !additional.insert(rule)
        {
            return invalid_data(format!(
                "checkBoundaries.additionalRules: unknown or duplicate rule '{rule}'"
            ));
        }
    }

    for rule in config.check_boundaries.additional_rule_severity.keys() {
        if !additional.iter().any(|enabled| *enabled == rule) {
            return invalid_data(format!(
                "checkBoundaries.additionalRuleSeverity: rule '{rule}' must be enabled and optional"
            ));
        }
    }
    let mut exceptions = std::collections::BTreeSet::new();
    for exception in &config.check_boundaries.additional_rule_exceptions {
        let valid_file = !exception.source_file.contains(['\\', ':', '*', '?', '\0'])
            && exception
                .source_file
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        if !additional.contains(&exception.rule)
            || !valid_file
            || exception.import_path.trim().is_empty()
            || exception.reason.trim().is_empty()
            || !exceptions.insert((
                &exception.rule,
                &exception.source_file,
                &exception.import_path,
            ))
        {
            return invalid_data("checkBoundaries.additionalRuleExceptions: expected unique enabled rule, normalized sourceFile, importPath and reason");
        }
    }
    validate_capability_config(&config.check_boundaries.capabilities)?;
    validate_capability_names(
        "checkBoundaries.policy.shared.denyCapabilities",
        &config.check_boundaries.policy.shared.deny_capabilities,
    )?;

    Ok(())
}

fn validate_relative_path(field: &str, value: &str) -> io::Result<()> {
    if value.is_empty() {
        return invalid_data(format!("{field} must not be empty"));
    }
    if Path::new(value).is_absolute() {
        return invalid_data(format!("{field} must be relative"));
    }
    Ok(())
}

fn validate_capability_config(config: &CapabilityConfig) -> io::Result<()> {
    for (source, capabilities) in &config.external {
        if source.trim().is_empty() {
            return invalid_data("checkBoundaries.capabilities.external keys must not be empty");
        }
        let wildcard_count = source.chars().filter(|value| *value == '*').count();
        if wildcard_count > 0 && (wildcard_count != 1 || !source.ends_with('*')) {
            return invalid_data(format!(
                "external capability matcher must use at most one trailing '*': {source}"
            ));
        }
        validate_capability_names(
            &format!("checkBoundaries.capabilities.external.{source}"),
            capabilities,
        )?;
    }

    for (package, capabilities) in &config.packages {
        if package.trim().is_empty() || package.contains('/') || package.contains('\\') {
            return invalid_data(format!(
                "workspace capability package must be a direct package name: {package}"
            ));
        }
        validate_capability_names(
            &format!("checkBoundaries.capabilities.packages.{package}"),
            capabilities,
        )?;
    }

    validate_capability_names("checkBoundaries.capabilities.apps", &config.apps)
}

fn validate_capability_names(field: &str, capabilities: &[String]) -> io::Result<()> {
    if capabilities
        .iter()
        .any(|capability| capability.trim().is_empty())
    {
        return invalid_data(format!("{field} must not contain empty capability names"));
    }
    Ok(())
}

fn load_domain_manifests(
    root: &Path,
    config: &BoundraConfig,
) -> io::Result<(BTreeMap<String, DomainManifest>, BTreeMap<String, String>)> {
    let mut domains = BTreeMap::new();
    let mut domain_roots = BTreeMap::new();
    let domains_root = root.join(&config.paths.domains);

    if !domains_root.exists() {
        return Ok((domains, domain_roots));
    }

    let mut manifest_paths = Vec::new();
    collect_domain_manifest_paths(
        &domains_root,
        &config.domain.manifest_file,
        &mut manifest_paths,
    )?;
    manifest_paths.sort();

    for manifest_path in manifest_paths {
        let domain_root = manifest_path
            .parent()
            .expect("a discovered manifest always has a parent");
        let absolute_root;
        let folder_name = match domain_root.file_name() {
            Some(name) => Some(name),
            None => {
                absolute_root = absolute_normalized_path(domain_root)?;
                absolute_root.file_name()
            }
        };
        let fallback_name = folder_name
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "domain root must use valid UTF-8: {}",
                        manifest_path.display()
                    ),
                )
            })?
            .to_string();

        let manifest =
            load_domain_manifest(&manifest_path, &fallback_name, &config.domain.public_api)?;
        validate_domain_manifest(domain_root, &fallback_name, &manifest)?;

        let relative_root = domain_root.strip_prefix(root).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "domain root is outside the project: {}",
                    domain_root.display()
                ),
            )
        })?;
        let relative_root = relative_root.to_str().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "domain root must use valid UTF-8: {}",
                    manifest_path.display()
                ),
            )
        })?;
        let relative_root = relative_root.replace('\\', "/");
        if let Some(existing_root) = domain_roots.get(&manifest.name) {
            return invalid_data(format!(
                "duplicate domain name '{}': {} and {}",
                manifest.name, existing_root, relative_root
            ));
        }

        domain_roots.insert(manifest.name.clone(), relative_root);
        domains.insert(manifest.name.clone(), manifest);
    }

    validate_domain_dependencies(&domains)?;
    Ok((domains, domain_roots))
}

fn collect_domain_manifest_paths(
    directory: &Path,
    manifest_file: &str,
    manifests: &mut Vec<PathBuf>,
) -> io::Result<()> {
    let mut entries = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_domain_manifest_paths(&path, manifest_file, manifests)?;
        } else if file_type.is_file() && entry.file_name() == manifest_file {
            manifests.push(path);
        }
    }

    Ok(())
}

pub fn load_domain_manifest(
    path: &Path,
    fallback_name: &str,
    default_public_api: &PublicApi,
) -> io::Result<DomainManifest> {
    let content = fs::read_to_string(path)?;
    let raw = parse_json_file::<RawDomainManifest>(path, &content)?;

    Ok(raw.into_manifest(fallback_name, default_public_api))
}

fn validate_domain_manifest(
    domain_root: &Path,
    folder_name: &str,
    manifest: &DomainManifest,
) -> io::Result<()> {
    if manifest.name != folder_name {
        return invalid_data(format!(
            "domain manifest name '{}' must match folder name '{}'",
            manifest.name, folder_name
        ));
    }

    for public_path in manifest.public_api.all_paths() {
        validate_public_api_path(public_path)?;
        let relative = public_path.strip_prefix("./").unwrap_or(public_path);
        let file_path = domain_root.join(relative);
        if !file_path.exists() {
            return invalid_data(format!(
                "public API path does not exist for domain '{}': {}",
                manifest.name, public_path
            ));
        }
    }

    Ok(())
}

fn validate_domain_dependencies(domains: &BTreeMap<String, DomainManifest>) -> io::Result<()> {
    for manifest in domains.values() {
        for dependency in &manifest.depends_on {
            if !domains.contains_key(dependency) {
                return invalid_data(format!(
                    "domain '{}' depends on unknown domain '{}'",
                    manifest.name, dependency
                ));
            }
        }
    }

    if let Some(cycle) = find_domain_dependency_cycle(domains) {
        return invalid_data(format!(
            "domain dependency cycle detected: {}",
            cycle.join(" -> ")
        ));
    }

    Ok(())
}

pub fn find_domain_dependency_cycle(
    domains: &BTreeMap<String, DomainManifest>,
) -> Option<Vec<String>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum VisitState {
        Visiting,
        Visited,
    }

    fn visit(
        domain: &str,
        domains: &BTreeMap<String, DomainManifest>,
        states: &mut BTreeMap<String, VisitState>,
        stack: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        if states.get(domain) == Some(&VisitState::Visited) {
            return None;
        }
        if states.get(domain) == Some(&VisitState::Visiting) {
            let start = stack.iter().position(|entry| entry == domain).unwrap_or(0);
            let mut cycle = stack[start..].to_vec();
            cycle.push(domain.to_string());
            return Some(cycle);
        }

        states.insert(domain.to_string(), VisitState::Visiting);
        stack.push(domain.to_string());

        if let Some(manifest) = domains.get(domain) {
            for dependency in &manifest.depends_on {
                if let Some(cycle) = visit(dependency, domains, states, stack) {
                    return Some(cycle);
                }
            }
        }

        stack.pop();
        states.insert(domain.to_string(), VisitState::Visited);
        None
    }

    let mut states = BTreeMap::new();
    let mut stack = Vec::new();
    for domain in domains.keys() {
        if let Some(cycle) = visit(domain, domains, &mut states, &mut stack) {
            return Some(cycle);
        }
    }

    None
}

fn load_path_aliases(root: &Path) -> io::Result<Vec<PathAlias>> {
    let mut aliases = load_package_import_aliases(root)?;
    aliases.extend(load_tsconfig_path_aliases(root)?);
    aliases.sort_by_key(|alias| {
        (
            std::cmp::Reverse(alias.prefix.len() + alias.suffix.len()),
            std::cmp::Reverse(alias.exact),
        )
    });
    Ok(aliases)
}

fn load_package_import_aliases(root: &Path) -> io::Result<Vec<PathAlias>> {
    let workspace_root = absolute_normalized_path(root)?;
    let package_path = workspace_root.join("package.json");
    if !package_path.exists() {
        return Ok(Vec::new());
    }

    let content = fs::read_to_string(&package_path)?;
    let package = parse_json_file::<RawPackageJson>(&package_path, &content)?;
    let mut aliases = Vec::new();

    for (pattern, target) in package.imports.unwrap_or_default() {
        let Some(target) = target.as_str() else {
            continue;
        };
        if !pattern.starts_with('#') || pattern == "#" || !target.starts_with("./") {
            continue;
        }
        if pattern.matches('*').count() > 1 || target.matches('*').count() > 1 {
            return invalid_data(format!(
                "package import alias must use at most one '*': {pattern} -> {target}"
            ));
        }
        if pattern.contains('*') != target.contains('*') {
            return invalid_data(format!(
                "package import alias and target must use '*' together: {pattern} -> {target}"
            ));
        }

        let alias = build_path_alias(&workspace_root, &workspace_root, ".", &pattern, target)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "package import alias target must remain inside the workspace: {pattern} -> {target}"
                    ),
                )
            })?;
        aliases.push(alias);
    }

    Ok(aliases)
}

fn load_tsconfig_path_aliases(root: &Path) -> io::Result<Vec<PathAlias>> {
    let workspace_root = absolute_normalized_path(root)?;
    let tsconfig_path = workspace_root.join("tsconfig.json");
    if !tsconfig_path.exists() {
        return Ok(Vec::new());
    }

    let mut aliases = BTreeMap::new();
    let mut visiting = Vec::new();
    load_tsconfig_aliases_recursive(&workspace_root, &tsconfig_path, &mut visiting, &mut aliases)?;

    let mut aliases = aliases.into_values().collect::<Vec<_>>();
    // More specific aliases must be matched before broad aliases.
    aliases.sort_by_key(|alias| std::cmp::Reverse(alias.prefix.len() + alias.suffix.len()));
    Ok(aliases)
}

fn load_tsconfig_aliases_recursive(
    workspace_root: &Path,
    tsconfig_path: &Path,
    visiting: &mut Vec<PathBuf>,
    aliases: &mut BTreeMap<String, PathAlias>,
) -> io::Result<()> {
    let tsconfig_path = normalize_filesystem_path(tsconfig_path);
    if let Some(start) = visiting.iter().position(|path| path == &tsconfig_path) {
        let mut cycle = visiting[start..]
            .iter()
            .map(|path| display_path(path))
            .collect::<Vec<_>>();
        cycle.push(display_path(&tsconfig_path));
        return invalid_data(format!(
            "cyclic tsconfig extends chain: {}",
            cycle.join(" -> ")
        ));
    }

    visiting.push(tsconfig_path.clone());
    let raw = parse_tsconfig(&tsconfig_path)?;

    if let Some(extends) = &raw.extends {
        for parent in extends.values() {
            if !is_relative_or_absolute_tsconfig_reference(parent) {
                continue;
            }
            let parent_path = resolve_tsconfig_reference(&tsconfig_path, parent)?;
            load_tsconfig_aliases_recursive(workspace_root, &parent_path, visiting, aliases)?;
        }
    }

    if let Some(compiler_options) = raw.compiler_options {
        let base_url = compiler_options.base_url.as_deref().unwrap_or(".");
        if let Some(paths) = compiler_options.paths {
            for (alias, targets) in paths {
                let Some(target) = targets.first() else {
                    continue;
                };
                if alias.matches('*').count() > 1 || target.matches('*').count() > 1 {
                    continue;
                }
                let Some(path_alias) = build_path_alias(
                    workspace_root,
                    tsconfig_path.parent().unwrap_or_else(|| Path::new(".")),
                    base_url,
                    &alias,
                    target,
                ) else {
                    continue;
                };
                aliases.insert(alias, path_alias);
            }
        }
    }

    visiting.pop();
    Ok(())
}

fn parse_tsconfig(path: &Path) -> io::Result<RawTsConfig> {
    let content = fs::read_to_string(path)?;
    let parse_options = jsonc_parser::ParseOptions {
        allow_comments: true,
        allow_loose_object_property_names: false,
        allow_trailing_commas: true,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
    };
    jsonc_parser::parse_to_serde_value::<RawTsConfig>(&content, &parse_options).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid JSONC in {}: {err}", display_path(path)),
        )
    })
}

fn is_relative_or_absolute_tsconfig_reference(reference: &str) -> bool {
    reference.starts_with('.') || Path::new(reference).is_absolute()
}

fn resolve_tsconfig_reference(tsconfig_path: &Path, reference: &str) -> io::Result<PathBuf> {
    let config_dir = tsconfig_path.parent().unwrap_or_else(|| Path::new("."));
    let mut candidate = if Path::new(reference).is_absolute() {
        PathBuf::from(reference)
    } else {
        config_dir.join(reference)
    };
    candidate = normalize_filesystem_path(&candidate);

    let candidates = if candidate.extension().is_some() {
        vec![candidate]
    } else {
        vec![
            candidate.clone(),
            candidate.with_extension("json"),
            candidate.join("tsconfig.json"),
        ]
    };
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "extended tsconfig does not exist: {reference} (from {})",
                    display_path(tsconfig_path)
                ),
            )
        })
}

fn build_path_alias(
    workspace_root: &Path,
    config_dir: &Path,
    base_url: &str,
    pattern: &str,
    target: &str,
) -> Option<PathAlias> {
    let (prefix, suffix, exact) = match pattern.split_once('*') {
        Some((prefix, suffix)) if !prefix.is_empty() => {
            (prefix.to_string(), suffix.to_string(), false)
        }
        Some(_) => return None,
        None if !pattern.is_empty() => (pattern.to_string(), String::new(), true),
        None => return None,
    };
    let target_pattern = target.split_once('*');
    let (target_prefix, target_suffix) =
        target_pattern.map_or((target, ""), |(prefix, suffix)| (prefix, suffix));
    let keep_trailing_separator = target_prefix.ends_with('/') || target_prefix.ends_with('\\');
    let absolute_target = normalize_filesystem_path(&config_dir.join(base_url).join(target_prefix));
    let relative = absolute_target.strip_prefix(workspace_root).ok()?;
    let mut normalized_prefix = display_path(relative);
    if keep_trailing_separator && !normalized_prefix.ends_with('/') {
        normalized_prefix.push('/');
    }
    Some(PathAlias {
        prefix,
        suffix,
        target_prefix: normalized_prefix,
        target_suffix: target_suffix.to_string(),
        target_uses_wildcard: target_pattern.is_some(),
        exact,
    })
}

fn absolute_normalized_path(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(normalize_filesystem_path(path));
    }
    Ok(normalize_filesystem_path(
        &std::env::current_dir()?.join(path),
    ))
}

fn normalize_filesystem_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn validate_public_api_path(path: &str) -> io::Result<()> {
    if path.is_empty() {
        return invalid_data("public API path must not be empty");
    }
    if Path::new(path).is_absolute() {
        return invalid_data(format!("public API path must be relative: {path}"));
    }
    if path.contains("/internal/")
        || path.starts_with("internal/")
        || path.starts_with("./internal/")
    {
        return invalid_data(format!(
            "public API path must not expose internal paths: {path}"
        ));
    }
    Ok(())
}

fn invalid_data<T>(message: impl Into<String>) -> io::Result<T> {
    Err(io::Error::new(io::ErrorKind::InvalidData, message.into()))
}

fn parse_json_file<'a, T>(path: &Path, content: &'a str) -> io::Result<T>
where
    T: Deserialize<'a>,
{
    serde_json::from_str(content).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid JSON in {}: {err}", display_path(path)),
        )
    })
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBoundraConfig {
    project: Option<RawProjectConfig>,
    paths: Option<RawProjectPaths>,
    domain: Option<RawDomainDefaults>,
    check_boundaries: Option<RawCheckBoundariesConfig>,
}

impl RawBoundraConfig {
    fn into_config(self) -> BoundraConfig {
        let mut config = BoundraConfig::default();

        if let Some(project) = self.project {
            if let Some(workspace_root) = project.workspace_root {
                config.project.workspace_root = workspace_root;
            }
        }

        if let Some(paths) = self.paths {
            if let Some(apps) = paths.apps {
                config.paths.apps = apps;
            }
            if let Some(domains) = paths.domains {
                config.paths.domains = domains;
            }
            if let Some(packages) = paths.packages {
                config.paths.packages = packages;
            }
            if let Some(crates) = paths.crates {
                config.paths.crates = crates;
            }
        }

        if let Some(domain) = self.domain {
            if let Some(manifest_file) = domain.manifest_file {
                config.domain.manifest_file = manifest_file;
            }
            if let Some(public_api) = domain.public_api {
                config.domain.public_api = public_api.into_public_api_with_default(&PublicApi {
                    client: Vec::new(),
                    server: Vec::new(),
                    shared: Vec::new(),
                });
            }
        }

        if let Some(check_boundaries) = self.check_boundaries {
            if let Some(severity) = check_boundaries.additional_rule_severity {
                config.check_boundaries.additional_rule_severity = severity;
            }
            if let Some(exceptions) = check_boundaries.additional_rule_exceptions {
                config.check_boundaries.additional_rule_exceptions = exceptions
                    .into_iter()
                    .map(|entry| RuleException {
                        rule: entry.rule,
                        source_file: entry.source_file,
                        import_path: entry.import_path,
                        reason: entry.reason,
                    })
                    .collect();
            }
            if let Some(additional_rules) = check_boundaries.additional_rules {
                config.check_boundaries.additional_rules = additional_rules;
            }
            if let Some(deny_domain_dependencies) = check_boundaries.deny_domain_dependencies {
                config.check_boundaries.deny_domain_dependencies = deny_domain_dependencies;
            }
            if let Some(include_extensions) = check_boundaries.include_extensions {
                config.check_boundaries.include_extensions = include_extensions;
            }
            if let Some(ignore) = check_boundaries.ignore {
                config.check_boundaries.ignore = ignore;
            }
            if let Some(capabilities) = check_boundaries.capabilities {
                if let Some(external) = capabilities.external {
                    config
                        .check_boundaries
                        .capabilities
                        .external
                        .extend(external);
                }
                if let Some(packages) = capabilities.packages {
                    config
                        .check_boundaries
                        .capabilities
                        .packages
                        .extend(packages);
                }
                if let Some(apps) = capabilities.apps {
                    config.check_boundaries.capabilities.apps = apps;
                }
            }
            if let Some(policy) = check_boundaries.policy {
                if let Some(shared) = policy.shared {
                    if let Some(deny_capabilities) = shared.deny_capabilities {
                        config.check_boundaries.policy.shared.deny_capabilities = deny_capabilities;
                    }
                }
            }
        }

        config
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProjectConfig {
    workspace_root: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawProjectPaths {
    apps: Option<String>,
    domains: Option<String>,
    packages: Option<String>,
    crates: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDomainDefaults {
    manifest_file: Option<String>,
    public_api: Option<RawPublicApi>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCheckBoundariesConfig {
    include_extensions: Option<Vec<String>>,
    ignore: Option<Vec<String>>,
    capabilities: Option<RawCapabilityConfig>,
    policy: Option<RawBoundaryPolicyConfig>,
    deny_domain_dependencies: Option<BTreeMap<String, Vec<String>>>,
    #[serde(default, deserialize_with = "deserialize_additional_rules")]
    additional_rules: Option<Vec<String>>,
    additional_rule_severity: Option<BTreeMap<String, RuleSeverity>>,
    #[serde(default, deserialize_with = "deserialize_additional_rule_exceptions")]
    additional_rule_exceptions: Option<Vec<RawRuleException>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawRuleException {
    rule: String,
    source_file: String,
    import_path: String,
    reason: String,
}

fn deserialize_additional_rule_exceptions<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<RawRuleException>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    struct ObjectEntry(
        #[serde(deserialize_with = "deserialize_exception_object")] RawRuleException,
    );

    fn deserialize_exception_object<'de, D>(deserializer: D) -> Result<RawRuleException, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ObjectVisitor;
        impl<'de> serde::de::Visitor<'de> for ObjectVisitor {
            type Value = RawRuleException;
            fn expecting(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an exception object")
            }
            fn visit_map<M>(self, map: M) -> Result<Self::Value, M::Error>
            where
                M: serde::de::MapAccess<'de>,
            {
                RawRuleException::deserialize(serde::de::value::MapAccessDeserializer::new(map))
            }
        }
        deserializer.deserialize_map(ObjectVisitor)
    }
    Vec::<ObjectEntry>::deserialize(deserializer).map(|entries| Some(entries.into_iter().map(|entry| entry.0).collect())).map_err(|err| serde::de::Error::custom(format!("checkBoundaries.additionalRuleExceptions must be an array of complete exceptions: {err}")))
}

fn deserialize_additional_rules<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Vec::<String>::deserialize(deserializer)
        .map(Some)
        .map_err(|err| {
            serde::de::Error::custom(format!(
                "checkBoundaries.additionalRules must be an array of strings: {err}"
            ))
        })
}

#[derive(Debug, Default, Deserialize)]
struct RawCapabilityConfig {
    external: Option<BTreeMap<String, Vec<String>>>,
    packages: Option<BTreeMap<String, Vec<String>>>,
    apps: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
struct RawBoundaryPolicyConfig {
    shared: Option<RawLayerCapabilityPolicy>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLayerCapabilityPolicy {
    deny_capabilities: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDomainManifest {
    name: Option<String>,
    public_api: Option<RawPublicApi>,
    depends_on: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTsConfig {
    extends: Option<RawTsConfigExtends>,
    compiler_options: Option<RawCompilerOptions>,
}

#[derive(Debug, Default, Deserialize)]
struct RawPackageJson {
    imports: Option<BTreeMap<String, serde_json::Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawTsConfigExtends {
    One(String),
    Many(Vec<String>),
}

impl RawTsConfigExtends {
    fn values(&self) -> Vec<&str> {
        match self {
            Self::One(value) => vec![value],
            Self::Many(values) => values.iter().map(String::as_str).collect(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCompilerOptions {
    base_url: Option<String>,
    paths: Option<BTreeMap<String, Vec<String>>>,
}

impl RawDomainManifest {
    fn into_manifest(self, fallback_name: &str, default_public_api: &PublicApi) -> DomainManifest {
        DomainManifest {
            name: self.name.unwrap_or_else(|| fallback_name.to_string()),
            public_api: self
                .public_api
                .map(|public_api| public_api.into_public_api_with_default(default_public_api))
                .unwrap_or_else(|| default_public_api.clone()),
            depends_on: self.depends_on.unwrap_or_default(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct RawPublicApi {
    client: Option<Vec<String>>,
    server: Option<Vec<String>>,
    shared: Option<Vec<String>>,
}

impl RawPublicApi {
    fn into_public_api_with_default(self, default_public_api: &PublicApi) -> PublicApi {
        PublicApi {
            client: self
                .client
                .unwrap_or_else(|| default_public_api.client.clone()),
            server: self
                .server
                .unwrap_or_else(|| default_public_api.server.clone()),
            shared: self
                .shared
                .unwrap_or_else(|| default_public_api.shared.clone()),
        }
    }
}

#[cfg(test)]
mod domain_root_index_tests {
    use super::{normalize_workspace_path, DomainRootIndex};
    use std::collections::BTreeMap;

    #[test]
    fn finds_deepest_domain_root_on_segment_boundaries() {
        let roots = BTreeMap::from([
            ("parent".to_string(), "domains/parent".to_string()),
            (
                "child".to_string(),
                "domains\\parent\\groups\\child".to_string(),
            ),
            ("other".to_string(), "domains/other".to_string()),
        ]);
        let index = DomainRootIndex::new(&roots);

        let child = normalize_workspace_path("domains/parent/groups/./child/server/file.ts");
        assert_eq!(
            index.find(&child),
            Some(("child", "domains/parent/groups/child"))
        );
        assert_eq!(
            index.find("domains/parent/shared/public.ts"),
            Some(("parent", "domains/parent"))
        );
        assert_eq!(index.find("domains/parent-extra/shared/public.ts"), None);
        assert_eq!(
            index.find("domains/parent/groups/child"),
            Some(("child", "domains/parent/groups/child"))
        );
        assert_eq!(index.find("apps/web/main.ts"), None);
    }
}
