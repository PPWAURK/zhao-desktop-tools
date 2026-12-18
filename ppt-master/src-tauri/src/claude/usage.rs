//! Models, token counts and what they cost.

use serde_json::Value;

/// The models the user can choose between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Model {
    Opus,
    Sonnet,
}

/// Dollars per million tokens.
#[derive(Debug, Clone, Copy)]
pub struct Prices {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

impl Model {
    pub fn parse(name: &str) -> Result<Model, String> {
        match name {
            "opus" => Ok(Model::Opus),
            "sonnet" => Ok(Model::Sonnet),
            other => Err(format!("Modèle inconnu : « {other} ».")),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Model::Opus => "claude-opus-5-5",
            Model::Sonnet => "claude-sonnet-5-5",
        }
    }

    pub fn prices(self) -> Prices {
        match self {
            Model::Opus => Prices { input: 4.0, output: 20.0, cache_read: 0.20, cache_write: 5.0 },
            Model::Sonnet => Prices { input: 2.0, output: 10.0, cache_read: 0.10, cache_write: 2.5 },
        }
    }
}

/// Tokens used so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

impl Usage {
    /// Takes the counts present in a `usage` object of the API; a missing field keeps its value.
    /// The API reports running totals for one answer, so they replace the previous numbers.
    pub fn merge(&mut self, usage: &Value) {
        let read = |key: &str, into: &mut u64| {
            if let Some(n) = usage[key].as_u64() {
                *into = n;
            }
        };
        read("input_tokens", &mut self.input);
        read("output_tokens", &mut self.output);
        read("cache_creation_input_tokens", &mut self.cache_write);
        read("cache_read_input_tokens", &mut self.cache_read);
    }

    pub fn plus(&self, other: &Usage) -> Usage {
        Usage {
            input: self.input + other.input,
            output: self.output + other.output,
            cache_write: self.cache_write + other.cache_write,
            cache_read: self.cache_read + other.cache_read,
        }
    }

    pub fn total_tokens(&self) -> u64 {
        self.input + self.output + self.cache_write + self.cache_read
    }

    /// Estimated cost in dollars at list prices.
    pub fn cost(&self, model: Model) -> f64 {
        let p = model.prices();
        let per_million = |tokens: u64, price: f64| tokens as f64 * price / 1_000_000.0;
        per_million(self.input, p.input)
            + per_million(self.output, p.output)
            + per_million(self.cache_read, p.cache_read)
            + per_million(self.cache_write, p.cache_write)
    }
}

/// "1,23 $ · 45 k tokens", the way the window shows it.
pub fn describe(usage: &Usage, model: Model) -> String {
    let dollars = format!("{:.2}", usage.cost(model)).replace('.', ",");
    format!("≈ {dollars} $ · {} k tokens", usage.total_tokens() / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_only_known_models() {
        assert_eq!(Model::parse("opus").unwrap(), Model::Opus);
        assert_eq!(Model::parse("sonnet").unwrap(), Model::Sonnet);
        assert!(Model::parse("gpt").is_err());
    }

    #[test]
    fn model_ids_have_no_date_suffix() {
        assert_eq!(Model::Opus.id(), "claude-opus-5-5");
        assert_eq!(Model::Sonnet.id(), "claude-sonnet-5-5");
    }

    #[test]
    fn computes_the_cost_of_each_kind_of_token() {
        let usage = Usage { input: 1_000_000, output: 1_000_000, cache_read: 1_000_000, cache_write: 1_000_000 };

        let cost = usage.cost(Model::Opus);

        assert!((cost - (4.0 + 20.0 + 0.20 + 5.0)).abs() < 1e-9, "{cost}");
    }

    #[test]
    fn merge_replaces_counts_and_keeps_missing_ones() {
        let mut usage = Usage { input: 5, output: 1, cache_write: 2, cache_read: 3 };

        usage.merge(&json!({"output_tokens": 40}));

        assert_eq!(usage, Usage { input: 5, output: 40, cache_write: 2, cache_read: 3 });
    }

    #[test]
    fn adds_usages_together() {
        let a = Usage { input: 1, output: 2, cache_write: 3, cache_read: 4 };

        assert_eq!(a.plus(&a), Usage { input: 2, output: 4, cache_write: 6, cache_read: 8 });
    }

    #[test]
    fn describes_the_cost_with_a_decimal_comma() {
        let usage = Usage { input: 0, output: 100_000, cache_write: 0, cache_read: 0 };

        assert_eq!(describe(&usage, Model::Opus), "≈ 2,00 $ · 100 k tokens");
    }
}
