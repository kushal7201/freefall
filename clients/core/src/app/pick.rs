//! Which installed local model plans when the user picked none. Only models
//! on this computer are ever picked by themselves; a hosted one is used only
//! after the user chose it.

use super::services::Model;

/// The memory of the computer, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    pub free: u64,
}

/// A computer sold with 12 GB: what it holds and what its graphics leave.
const ROOMY: u64 = 11_000_000_000;

/// What Freefall was tested with on a laptop without a graphics card, best
/// first, and the memory a computer needs for it next to everything else. A
/// name matches a model with that name and any tag, or exactly with a tag.
///
/// Gemma 4 E2B understands what was meant, in Hindi too, and answers a command
/// in about a second on two cores; without its eyes and ears it takes 3.4 GB.
pub const TESTED: &[(&str, u64)] = &[
    ("freefall/gemma4-e2b", ROOMY),
    ("gemma4:e2b-it-qat", ROOMY + 3_000_000_000),
    ("gemma4:e2b", ROOMY + 3_000_000_000),
    ("LiquidAI/lfm2.5-1.2b-instruct", 0),
    ("lfm3", 0),
    ("lfm2.5", 0),
];

/// Runs anywhere: what the brain is told while nothing is installed yet.
pub const SMALLEST: &str = "LiquidAI/lfm2.5-1.2b-instruct";

/// Left for everything else when a model is loaded.
const SPARE: u64 = 400_000_000;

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

fn tested(name: &str) -> Option<(usize, u64)> {
    TESTED
        .iter()
        .position(|(t, _)| name.eq_ignore_ascii_case(t) || family(name).eq_ignore_ascii_case(t))
        .map(|i| (i, TESTED[i].1))
}

/// `ollama:NAME`, or None when nothing usable is installed. A tested model
/// that the computer has the memory for wins; else the largest that still runs
/// at a usable speed without a graphics card, so a big one left from another
/// project does not freeze the computer. `memory` None: not known.
pub fn local(models: &[Model], memory: Option<Memory>) -> Option<String> {
    const COMFORTABLE: u64 = 2_600_000_000;
    let usable = || {
        models.iter().filter(|m| {
            let n = m.name.to_lowercase();
            !n.ends_with("-cloud") && !NEVER.iter().any(|w| n.contains(w))
        })
    };
    // A model that pushes everything else out of memory is slower than a
    // small one, and takes the rest of the computer with it.
    let fits = |m: &Model, needs: u64| match memory {
        _ if needs == 0 || m.loaded => true,
        Some(have) => have.total >= needs && have.free >= m.bytes + SPARE,
        None => false,
    };
    let best = usable()
        .filter_map(|m| Some((tested(&m.name)?, m)))
        .filter(|((_, needs), m)| fits(m, *needs))
        .min_by_key(|((rank, _), _)| *rank)
        .map(|(_, m)| m)
        .or_else(|| usable().filter(|m| m.bytes <= COMFORTABLE).max_by_key(|m| m.bytes))
        .or_else(|| usable().min_by_key(|m| m.bytes))?;
    Some(format!("ollama:{}", best.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;
    const LAPTOP: Option<Memory> = Some(Memory {
        total: 12 * GB + 700_000_000,
        free: 5 * GB,
    });

    fn model(name: &str, mb: u64) -> Model {
        Model {
            name: name.into(),
            bytes: mb * 1_000_000,
            vision: false,
            loaded: false,
        }
    }
    fn pick(models: &[(&str, u64)], memory: Option<Memory>) -> Option<String> {
        local(&models.iter().map(|(n, mb)| model(n, *mb)).collect::<Vec<_>>(), memory)
    }

    #[test]
    fn a_tested_model_wins_then_the_largest_comfortable_one() {
        let first = format!("{SMALLEST}:q4_0");
        assert_eq!(
            pick(&[("big:70b", 40_000), (&first, 700), ("other:3b", 2_000)], None),
            Some(format!("ollama:{first}"))
        );
        assert_eq!(
            pick(&[("big:70b", 40_000), ("a:1b", 900), ("b:3b", 2_000)], None).as_deref(),
            Some("ollama:b:3b")
        );
        assert_eq!(
            pick(&[("big:70b", 40_000), ("big:14b", 9_000)], LAPTOP).as_deref(),
            Some("ollama:big:14b"),
            "the smallest of those too big"
        );
    }

    #[test]
    fn the_better_one_is_used_where_there_is_room_for_it() {
        let both = [(SMALLEST, 700), ("freefall/gemma4-e2b:text", 3_350)];
        let on = |total, free| pick(&both, Some(Memory { total, free }));
        assert_eq!(pick(&both, LAPTOP).as_deref(), Some("ollama:freefall/gemma4-e2b:text"));
        let small = format!("ollama:{SMALLEST}");
        assert_eq!(on(8 * GB, 6 * GB), Some(small.clone()), "a small computer");
        assert_eq!(
            on(16 * GB, 2 * GB),
            Some(small.clone()),
            "a full one: nothing else is pushed out"
        );
        assert_eq!(pick(&both, None), Some(small), "nobody knows how much there is");
        let mut loaded = both.map(|(n, mb)| model(n, mb)).to_vec();
        loaded[1].loaded = true;
        let full = Some(Memory {
            total: 12 * GB,
            free: GB,
        });
        assert_eq!(
            local(&loaded, full).as_deref(),
            Some("ollama:freefall/gemma4-e2b:text"),
            "it is in memory already"
        );
        assert_eq!(
            pick(&[("gemma4:e2b-it-qat", 4_340)], LAPTOP).as_deref(),
            Some("ollama:gemma4:e2b-it-qat"),
            "the only one there is"
        );
    }

    #[test]
    fn never_something_that_cannot_plan() {
        assert_eq!(pick(&[], LAPTOP), None);
        assert_eq!(
            pick(&[("nomic-embed-text:latest", 274), ("gpt-oss:20b-cloud", 0)], LAPTOP),
            None
        );
    }
}
