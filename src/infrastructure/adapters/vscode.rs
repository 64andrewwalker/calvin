//! VS Code (GitHub Copilot) Adapter
//!
//! Generates output for VS Code with GitHub Copilot:
//! - `.github/instructions/<id>.instructions.md` - Instruction files (project scope)
//! - `~/.vscode/instructions/<id>.instructions.md` - Instruction files (user scope)
//!
//! Path matrix (from platform.md):
//! - Project scope: `.github/instructions/`
//! - User scope: `~/.vscode/instructions/`

use std::path::PathBuf;

use crate::domain::entities::{Asset, AssetKind, OutputFile};
use crate::domain::ports::target_adapter::{
    AdapterDiagnostic, AdapterError, DiagnosticSeverity, TargetAdapter,
};
use crate::domain::value_objects::{Scope, Target};

/// VS Code adapter
pub struct VSCodeAdapter;

impl VSCodeAdapter {
    pub fn new() -> Self {
        Self
    }

    /// Get the instructions directory based on scope
    fn instructions_dir(&self, scope: Scope) -> PathBuf {
        match scope {
            Scope::User => PathBuf::from("~/.vscode/instructions"),
            Scope::Project => PathBuf::from(".github/instructions"),
        }
    }

    /// Generate applyTo frontmatter for instruction files
    fn generate_instruction_frontmatter(&self, asset: &Asset) -> String {
        let mut fm = String::from("---\n");

        fm.push_str(&format!("description: {}\n", asset.description()));

        if let Some(apply) = asset.apply() {
            fm.push_str(&format!("applyTo: \"{}\"\n", apply));
        }

        fm.push_str(&super::format_extra_frontmatter(asset.extra_frontmatter()));

        fm.push_str("---\n");
        fm
    }
}

impl Default for VSCodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl TargetAdapter for VSCodeAdapter {
    fn target(&self) -> Target {
        Target::VSCode
    }

    fn compile(&self, asset: &Asset) -> Result<Vec<OutputFile>, AdapterError> {
        // Skills are not supported on VS Code / Copilot.
        if asset.kind() == AssetKind::Skill {
            return Ok(Vec::new());
        }

        let mut outputs = Vec::new();

        // All assets generate individual .instructions.md files
        let instructions_dir = self.instructions_dir(asset.scope());
        let path = instructions_dir.join(format!("{}.instructions.md", asset.id()));

        let frontmatter = self.generate_instruction_frontmatter(asset);
        let footer = self.footer(&asset.source_path_normalized());
        let content = format!("{}\n{}\n\n{}", frontmatter, asset.content().trim(), footer);

        outputs.push(OutputFile::new(path, content, self.target()));

        Ok(outputs)
    }

    fn validate(&self, output: &OutputFile) -> Vec<AdapterDiagnostic> {
        let mut diagnostics = Vec::new();

        if output.content().trim().is_empty() {
            diagnostics.push(AdapterDiagnostic {
                severity: DiagnosticSeverity::Warning,
                message: "Generated output is empty".to_string(),
            });
        }

        if output.content().contains("TODO") {
            diagnostics.push(AdapterDiagnostic {
                severity: DiagnosticSeverity::Info,
                message: "Output contains TODO markers".to_string(),
            });
        }

        diagnostics
    }

    fn security_baseline(
        &self,
        _config: &crate::config::Config,
    ) -> Result<Vec<OutputFile>, AdapterError> {
        // VS Code doesn't have a central security config
        // Security is handled via settings.json in the IDE
        Ok(Vec::new())
    }

    fn post_compile(&self, assets: &[Asset]) -> Result<Vec<OutputFile>, AdapterError> {
        use crate::domain::value_objects::Scope;

        let mut outputs = Vec::new();

        // Only generate AGENTS.md for project-scope deployments
        // AGENTS.md is a project-level index file that should be in the project root
        // For home scope deployments, we skip it to avoid creating ~/AGENTS.md
        let has_project_scope_assets = assets
            .iter()
            .any(|a| a.scope() == Scope::Project && a.kind() != AssetKind::Skill);

        if has_project_scope_assets {
            let project_assets: Vec<_> = assets
                .iter()
                .filter(|a| a.scope() == Scope::Project)
                .cloned()
                .collect();
            let agents_content = generate_agents_md(&project_assets);
            outputs.push(OutputFile::new("AGENTS.md", agents_content, self.target()));
        }

        Ok(outputs)
    }
}

/// Push a section to AGENTS.md content if there are assets of that kind
fn push_asset_section(content: &mut String, title: &str, assets: &[&Asset]) {
    if !assets.is_empty() {
        content.push_str(&format!("## {}\n\n", title));
        for asset in assets {
            content.push_str(&format("- **{}**: {}\n", asset.id(), asset.description()));
        }
        content.push('\n');
    }
}

/// Generate AGENTS.md summary index from all assets
fn generate_agents_md(assets: &[Asset]) -> String {
    let mut content = String::from("# AGENTS.md\n\n");
    content.push_str("<!-- Generated by Calvin. DO NOT EDIT. -->\n\n");
    content.push_str("This file provides an index of available AI agents and workflows.\n\n");

    // Group by kind
    let policies: Vec<_> = assets
        .iter()
        .filter(|a| a.kind() == AssetKind::Policy)
        .collect();
    let actions: Vec<_> = assets
        .iter()
        .filter(|a| a.kind() == AssetKind::Action)
        .collect();
    let agents: Vec<_> = assets
        .iter()
        .filter(|a| a.kind() == AssetKind::Agent)
        .collect();

    push_asset_section(&mut content, "Policies", &policies);
    push_asset_section(&mut content, "Actions", &actions);
    push_asset_section(&mut content, "Agents", &agents);

    content
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn create_policy_asset(id: &str, description: &str, content: &str) -> Asset {
        Asset::new(id, format!("policies/{}.md", id), description, content)
            .with_kind(AssetKind::Policy)
    }

    fn create_action_asset(id: &str, description: &str, content: &str) -> Asset {
        Asset::new(id, format!("actions/{}.md", id), description, content)
            .with_kind(AssetKind::Action)
    }

    fn create_skill_asset(id: &str, description: &str, content: &str) -> Asset {
        let supplementals: HashMap<PathBuf, String> = HashMap::new();
        Asset::new(id, format!("skills/{}/SKILL.md", id), description, content)
            .with_kind(AssetKind::Skill)
            .with_supplementals(supplementals)
    }

    fn create_agent_asset(id: &str, description: &str, content: &str) -> Asset {
        Asset::new(id, format!("agents/{}.md", id), description, content)
            .with_kind(AssetKind::Agent)
    }

    // === TDD: Compile Tests ===

    #[test]
    fn compile_policy_project_scope() {
        let adapter = VSCodeAdapter::new();
        let asset = create_policy_asset("code-style", "Code style guidelines", "# Style\n\nRules.");

        let outputs = adapter.compile(&asset).unwrap();

        assert_eq!(outputs.len(), 1);
        assert_eq!(
            outputs[0].path(),
            &PathBuf::from(".github/instructions/code-style.instructions.md")
        );
    }

    #[test]
    fn compile_policy_user_scope() {
        let adapter = VSCodeAdapter::new();
        let asset = create_policy_asset("global-style", "Global guidelines", "# Global")
            .with_scope(Scope::User);

        let outputs = adapter.compile(&asset).unwrap();

        assert_eq!(
            outputs[0].path(),
            &PathBuf::from("~/.vscode/instructions/global-style.instructions.md")
        );
    }

    #[test]
    fn compile_action_generates_instruction() {
        let adapter = VSCodeAdapter::new();
        let asset = create_action_asset("gen-tests", "Generate tests", "# Generate");

        let outputs = adapter.compile(&asset).unwrap();

        assert_eq!(outputs.len(), 1);
        assert_eq!(
            outputs[0].path(),
            &PathBuf::from(".github/instructions/gen-tests.instructions.md")
        );
    }

    #[test]
    fn test_vscode_compile_skill_returns_empty() {
        let adapter = VSCodeAdapter::new();
        let asset = create_skill_asset("my-skill", "My skill", "# Instructions");

        let outputs = adapter.compile(&asset).unwrap();
        assert!(outputs.is_empty());
    }

    #[test]
    fn compile_with_apply_includes_applyto() {
        let adapter = VSCodeAdapter::new();
        let asset = create_policy_asset("rust-style", "Rust rules", "# Rust").with_apply("**/*.rs");

        let outputs = adapter.compile(&asset).unwrap();

        assert!(outputs[0].content().contains("applyTo: \"**/*.rs\""));
    }

    #[test]
    fn compile_includes_frontmatter() {
        let adapter = VSCodeAdapter::new();
        let asset = create_policy_asset("test", "Test description", "Content");

        let outputs = adapter.compile(&asset).unwrap();

        assert!(outputs[0].content().starts_with("---\n"));
        assert!(outputs[0]
            .content()
            .contains("description: Test description"));
    }

    #[test]
    fn compile_includes_footer() {
        let adapter = VSCodeAdapter::new();
        let asset = create_policy_asset("test", "desc", "content");

        let outputs = adapter.compile(&asset).unwrap();

        assert!(outputs[0].content().contains("Generated by Calvin"));
        assert!(outputs[0].content().contains("DO NOT EDIT"));
    }

    // === TDD: Validate Tests ===

    #[test]
    fn validate_empty_content_warns() {
        let adapter = VSCodeAdapter::new();
        let output = OutputFile::new(
            ".github/instructions/test.instructions.md",
            "",
            Target::VSCode,
        );

        let diags = adapter.validate(&output);

        assert!(!diags.is_empty());
        assert!(diags.iter().any(|d| d.message.contains("empty")));
    }

    #[test]
    fn validate_todo_marker_info() {
        let adapter = VSCodeAdapter::new();
        let output = OutputFile::new(
            ".github/instructions/test.instructions.md",
            "# TODO: implement this",
            Target::VSCode,
        );

        let diags = adapter.validate(&output);

        assert!(diags
            .iter()
            .any(|d| { d.message.contains("TODO") && d.severity == DiagnosticSeverity::Info }));
    }

    #[test]
    fn validate_valid_content_no_warnings() {
        let adapter = VSCodeAdapter::new();
        let output = OutputFile::new(
            ".github/instructions/test.instructions.md",
            "---\ndescription: Test\n---\n\n# Content",
            Target::VSCode,
        );

        let diags = adapter.validate(&output);

        // Should only have warnings for actual issues
        assert!(diags.iter().all(|d| !d.message.contains("empty")));
    }

    // === TDD: Security Baseline ===

    #[test]
    fn security_baseline_returns_empty() {
        let adapter = VSCodeAdapter::new();
        let config = crate::config::Config::default();

        let baseline = adapter.security_baseline(&config).unwrap();

        assert!(baseline.is_empty());
    }

    // === TDD: Trait Implementation ===

    #[test]
    fn adapter_target_is_vscode() {
        let adapter = VSCodeAdapter::new();
        assert_eq!(adapter.target(), Target::VSCode);
    }

    #[test]
    fn adapter_version_is_one() {
        let adapter = VSCodeAdapter::new();
        assert_eq!(adapter.version(), 1);
    }

    // === TDD: Frontmatter ===

    #[test]
    fn frontmatter_format_correct() {
        let adapter = VSCodeAdapter::new();
        let asset = create_policy_asset("test", "Test description", "");

        let fm = adapter.generate_instruction_frontmatter(&asset);

        assert!(fm.starts_with("---\n"));
        assert!(fm.ends_with("---\n"));
        assert!(fm.contains("description: Test description"));
    }

    #[test]
    fn frontmatter_with_apply() {
        let adapter = VSCodeAdapter::new();
        let asset = create_policy_asset("test", "desc", "").with_apply("*.ts");

        let fm = adapter.generate_instruction_frontmatter(&asset);

        assert!(fm.contains("applyTo: \"*.ts\""));
    }

    // === TDD: Agent Tests ===

    #[test]
    fn test_agents_md_includes_agents_section() {
        // Create array with: 1 policy, 1 action, 1 agent
        let assets = vec![
            create_policy_asset("code-style", "Code style guidelines", "# Style"),
            create_action_asset("gen-tests", "Generate tests", "# Generate"),
            create_agent_asset("reviewer", "Code review agent", "# Review code"),
        ];

        let result = generate_agents_md(&assets);

        // Assert result contains "## Agents"
        assert!(
            result.contains("## Agents"),
            "AGENTS.md should contain '## Agents' section"
        );
        // Assert result contains the agent ID and description
        assert!(
            result.contains("**reviewer**"),
            "AGENTS.md should contain the agent ID 'reviewer'"
        );
        assert!(
            result.contains("Code review agent"),
            "AGENTS.md should contain the agent description"
        );
    }

    #[test]
    fn compile_agent_generates_instruction_file() {
        let adapter = VSCodeAdapter::new();
        let asset = create_agent_asset("reviewer", "Code review agent", "# Review code");

        let outputs = adapter.compile(&asset).unwrap();

        // Assert output path is `.github/instructions/<id>.instructions.md`
        assert_eq!(outputs.len(), 1);
        assert_eq!(
            outputs[0].path(),
            &PathBuf::from(".github/instructions/reviewer.instructions.md")
        );
        // Assert content includes agent description
        assert!(
            outputs[0].content().contains("Code review agent"),
            "Output should contain the agent description"
        );
    }

    #[test]
    fn post_compile_with_agents_includes_agents_section() {
        let adapter = VSCodeAdapter::new();
        // Create assets array with an agent
        let assets = vec![
            create_policy_asset("code-style", "Code style guidelines", "# Style"),
            create_agent_asset("reviewer", "Code review agent", "# Review code"),
        ];

        let outputs = adapter.post_compile(&assets).unwrap();

        // Find AGENTS.md in outputs
        let agents_md = outputs
            .iter()
            .find(|o| o.path().to_string_lossy().contains("AGENTS.md"))
            .expect("post_compile should generate AGENTS.md");

        // Assert it contains "## Agents" section
        assert!(
            agents_md.content().contains("## Agents"),
            "AGENTS.md should contain '## Agents' section"
        );
        // Assert it contains the agent's ID and description
        assert!(
            agents_md.content().contains("**reviewer**"),
            "AGENTS.md should contain the agent ID 'reviewer'"
        );
        assert!(
            agents_md.content().contains("Code review agent"),
            "AGENTS.md should contain the agent description"
        );
    }
}
