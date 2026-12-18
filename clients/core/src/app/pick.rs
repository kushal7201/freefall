//! Which installed local model plans when the user picked none. Only models
//! on this computer are ever picked by themselves; a hosted one is used only
//! after the user chose it.

use super::services::Model;

/// What Freefall was tested with on a small laptop, best first. A name
/// matches a model with that name and any tag, or exactly with a tag.
pub const TESTED: &[&str] = &["LiquidAI/lfm2.5-1.2b-instruct", "lfm3", "lfm2.5"];

/// Too small to follow instructions, or not made for them.
const NEVER: [&str; 8] = [
    "embed",
    "minilm",
    "bge",
    "rerank",
    "guard",
    "whisper",
    "moondream",
    "vision-only",
];

fn family(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

fn tested(name: &str) -> Option<usize> {
    TESTED
        .iter()
        .position(|t| name.eq_ignore_ascii_case(t) || family(name).eq_ignore_ascii_case(t))
}

/// `ollama:NAME`, or None when nothing usable is installed. A tested model
/// wins; else the largest that still runs at a usable speed without a
/// graphics card, so a big one left from another project does not freeze the
/// computer.
pub fn local(models: &[Model]) -> Option<String> {
    const COMFORTABLE: u64 = 2_600_000_000;
    let usable = || {
        models.iter().filter(|m| {
            let n = m.name.to_lowercase();
            !n.ends_with("-cloud") && !NEVER.iter().any(|w| n.contains(w))
        })
    };
    let best = usable()
        .filter_map(|m| Some((tested(&m.name)?, m)))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, m)| m)
        .or_else(|| usable().filter(|m| m.bytes <= COMFORTABLE).max_by_key(|m| m.bytes))
        .or_else(|| usable().min_by_key(|m| m.bytes))?;
    Some(format!("ollama:{}", best.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(name: &str, mb: u64) -> Model {
        Model {
            name: name.into(),
            bytes: mb * 1_000_000,
            vision: false,
            loaded: false,
        }
    }
    fn pick(models: &[(&str, u64)]) -> Option<String> {
        local(&models.iter().map(|(n, mb)| model(n, *mb)).collect::<Vec<_>>())
    }

    #[test]
    fn a_tested_model_wins_then_the_largest_comfortable_one() {
        let first = format!("{}:q4_0", TESTED[0]);
        assert_eq!(
            pick(&[("big:70b", 40_000), (&first, 700), ("other:3b", 2_000)]),
            Some(format!("ollama:{first}"))
        );
        assert_eq!(
            pick(&[("big:70b", 40_000), ("a:1b", 900), ("b:3b", 2_000)]).as_deref(),
            Some("ollama:b:3b")
        );
        assert_eq!(
            pick(&[("big:70b", 40_000), ("big:14b", 9_000)]).as_deref(),
            Some("ollama:big:14b"),
            "the smallest of those too big"
        );
    }

    #[test]
    fn never_something_that_cannot_plan() {
        assert_eq!(pick(&[]), None);
        assert_eq!(
            pick(&[("nomic-embed-text:latest", 274), ("gpt-oss:20b-cloud", 0)]),
            None
        );
    }
}
