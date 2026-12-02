//! Built-in ignore templates (spec 7.3).

pub struct Template {
    pub id: &'static str,
    pub label: &'static str,
    pub patterns: &'static [&'static str],
}

pub const GENERAL: &[&str] = &[
    ".DS_Store",
    "._*",
    ".Spotlight-V100",
    ".Trashes",
    "*.swp",
    "*~",
];

static TEMPLATES: &[Template] = &[
    Template {
        id: "none",
        label: "None",
        patterns: &[],
    },
    Template {
        id: "python",
        label: "Python",
        patterns: &[
            "__pycache__/",
            "*.pyc",
            ".venv/",
            "venv/",
            "env/",
            ".pytest_cache/",
            ".mypy_cache/",
            ".ruff_cache/",
            ".tox/",
            "build/",
            "dist/",
            "*.egg-info/",
        ],
    },
    Template {
        id: "node",
        label: "Node / React",
        patterns: &[
            "node_modules/",
            "dist/",
            "build/",
            ".next/",
            ".nuxt/",
            ".turbo/",
            ".parcel-cache/",
            "coverage/",
            ".cache/",
        ],
    },
    Template {
        id: "rust",
        label: "Rust",
        patterns: &["target/"],
    },
    Template {
        id: "go",
        label: "Go",
        patterns: &["vendor/", "bin/"],
    },
    Template {
        id: "java",
        label: "Java / Kotlin",
        patterns: &["target/", "build/", ".gradle/", "out/", "*.class"],
    },
    Template {
        id: "dotnet",
        label: ".NET",
        patterns: &["bin/", "obj/"],
    },
    Template {
        id: "flutter",
        label: "Flutter / Dart",
        patterns: &[".dart_tool/", "build/", ".pub-cache/"],
    },
    Template {
        id: "swift",
        label: "Swift / Xcode",
        patterns: &["DerivedData/", ".build/", "Pods/", "*.xcuserstate"],
    },
];

pub fn all_templates() -> &'static [Template] {
    TEMPLATES
}

/// GENERAL + template patterns, de-duplicated, order kept. Unknown id → GENERAL only.
pub fn patterns_for(template_id: &str) -> Vec<String> {
    let extra: &[&str] = TEMPLATES
        .iter()
        .find(|t| t.id == template_id)
        .map(|t| t.patterns)
        .unwrap_or(&[]);
    let mut out: Vec<String> = Vec::new();
    for p in GENERAL.iter().chain(extra.iter()) {
        if !out.iter().any(|o| o == p) {
            out.push((*p).to_string());
        }
    }
    out
}
