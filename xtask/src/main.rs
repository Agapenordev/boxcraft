use craft_xtask::layers::{self, Class, Policy};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn main() -> Result {
    let root = craft_xtask::runner::root(Path::new(env!("CARGO_MANIFEST_DIR")))?;
    match std::env::args().nth(1).as_deref() {
        Some("parity") => parity(&std::fs::read_to_string(root.join("docs/FEATURES.md"))?),
        Some("layers") => check_layers(&root),
        _ => Err("Usage: cargo xtask <layers|parity>".into()),
    }
}

fn check_layers(root: &Path) -> Result {
    let policy = Policy {
        ui_crates: &["egui*", "eframe", "winit", "craft-ui*", "craft-dialogs"],
        ui_min_layer: 4,
        sideways: &[("boxcraft-cli", "boxcraft-mcp"), ("boxcraft-cli", "boxcraft-provider")],
        ..Policy::new(&[
            ("boxcraft-model", Class::Layer(0)),
            ("boxcraft-host", Class::Layer(1)),
            ("boxcraft-io", Class::Layer(1)),
            ("boxcraft-engine", Class::Layer(2)),
            ("boxcraft-mcp", Class::Layer(3)),
            ("boxcraft-cli", Class::Layer(3)),
            ("boxcraft-provider", Class::Layer(3)),
            ("boxcraft-server", Class::Layer(4)),
            ("boxcraft-ui-egui", Class::Layer(4)),
            ("boxcraft", Class::Layer(5)),
            ("xtask", Class::BuildTool),
        ])
    };
    let metadata = layers::cargo_metadata(root, layers::DEFAULT_METADATA_LIMIT)?;
    let packages = layers::from_metadata(&metadata)?;
    let violations = layers::check(&policy, &packages)?;
    if !violations.is_empty() {
        for violation in violations {
            eprintln!("{violation}");
        }
        return Err("Dependency layer violation".into());
    }
    println!("Checked {} workspace packages", packages.len());
    Ok(())
}

fn parity(markdown: &str) -> Result {
    let mut ids = BTreeSet::new();
    let mut counts = BTreeMap::new();
    let mut chapters = BTreeSet::new();
    for (index, line) in markdown.lines().enumerate() {
        if !line.starts_with('|') || line.starts_with("| ID ") || line.starts_with("| ---") {
            continue;
        }
        let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
        let [id, refs, behavior, stage, status] = cells.as_slice() else {
            return Err(format!("Malformed row on line {}", index + 1).into());
        };
        if id.is_empty()
            || !ids.insert(*id)
            || behavior.is_empty()
            || refs.is_empty()
            || !matches!(*stage, "M0" | "M1" | "M2" | "M3" | "M4")
            || !matches!(*status, "Working" | "Partial" | "Planned")
        {
            return Err(format!("Invalid or duplicate row on line {}", index + 1).into());
        }
        for reference in refs.split_whitespace() {
            if let Some(chapter) = reference.strip_prefix('W') {
                let chapter = chapter.parse::<usize>()?;
                if !(1..=19).contains(&chapter) {
                    return Err(format!("Unknown chapter {reference} in {id}").into());
                }
                chapters.insert(chapter);
            } else if !matches!(reference, "V" | "25" | "26a" | "26b" | "Craft") {
                return Err(format!("Unknown source {reference} in {id}").into());
            }
        }
        *counts.entry(*status).or_insert(0) += 1;
    }
    for chapter in 1..=19 {
        if !chapters.contains(&chapter) {
            return Err(format!("No reference to Workstation chapter {chapter}").into());
        }
    }
    println!("{} feature groups across {} Workstation chapters", ids.len(), chapters.len());
    for (status, count) in counts {
        println!("{status}  {count}");
    }
    Ok(())
}
