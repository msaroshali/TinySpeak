//! Native TinyASR context biasing builder + single-pass replacements + phonetic/fuzzy custom-word matcher.

use crate::config::{CommandsConfig, CustomWordsConfig};
use regex::{Regex, RegexBuilder};
use std::collections::HashSet;

const NO_SWALLOW_LEAD_WORDS: &[&str] = &[
    "open", "launch", "go", "to", "search", "slash", "forward", "the", "a", "an", "for", "in",
    "on", "of", "at", "is", "my", "please", "can", "you",
];

#[derive(Debug, Clone)]
pub struct ContextBias {
    pub title: String,
    pub description: String,
    pub score: f32,
}

pub struct CustomWordProcessor {
    pub words: Vec<String>,
    pub bias_score: f32,
    pub fuzzy_matching: bool,
    pub fuzzy_threshold: f64,
    repl_regex: Option<Regex>,
    repl_values: Vec<String>,
    protected_outputs: HashSet<String>,
    secondary_vocab: Vec<String>,
    fuzzy_targets: Vec<String>,
}

impl CustomWordProcessor {
    pub fn new(cfg: &CustomWordsConfig, cmds: &CommandsConfig) -> Self {
        let words: Vec<String> = cfg
            .words
            .iter()
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty())
            .collect();

        // Build single-pass longest-first regex for explicit replacements
        let mut pairs: Vec<(String, String)> = cfg
            .replacements
            .iter()
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect();
        pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));

        let mut group_patterns = Vec::new();
        let mut repl_values = Vec::new();
        let mut protected_outputs = HashSet::new();

        for (k, v) in pairs {
            let parts: Vec<String> = k
                .split(|c: char| c.is_whitespace() || c == '.')
                .filter(|p| !p.is_empty())
                .map(regex::escape)
                .collect();
            if parts.is_empty() {
                continue;
            }
            let idx = repl_values.len();
            protected_outputs.insert(v.to_lowercase());
            repl_values.push(v);
            // Word boundary guards compatible with Rust `regex` (no lookaround needed: \b works cleanly on alnum)
            group_patterns.push(format!(r"(?P<r{idx}>\b{}\b)", parts.join(r"[\s.,-]*")));
        }

        let repl_regex = if group_patterns.is_empty() {
            None
        } else {
            RegexBuilder::new(&group_patterns.join("|"))
                .case_insensitive(true)
                .build()
                .ok()
        };

        let mut sec: Vec<String> = cmds
            .sites
            .keys()
            .chain(cmds.apps.keys())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        sec.sort();
        sec.dedup();

        let mut fuzzy_targets = words.clone();
        fuzzy_targets.sort_by(|a, b| {
            normalize_compact(b)
                .len()
                .cmp(&normalize_compact(a).len())
                .then_with(|| b.split_whitespace().count().cmp(&a.split_whitespace().count()))
        });

        Self {
            words,
            bias_score: cfg.bias_score,
            fuzzy_matching: cfg.fuzzy_matching,
            fuzzy_threshold: cfg.fuzzy_threshold,
            repl_regex,
            repl_values,
            protected_outputs,
            secondary_vocab: sec,
            fuzzy_targets,
        }
    }

    pub fn build_context_bias(&self) -> ContextBias {
        ContextBias {
            title: self.words.join(", "),
            description: self.secondary_vocab.join(", "),
            score: self.bias_score,
        }
    }

    pub fn apply(&self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }

        // 1. Single-pass longest-first exact replacements
        let mut result = if let Some(re) = &self.repl_regex {
            re.replace_all(text, |caps: &regex::Captures| {
                for (idx, val) in self.repl_values.iter().enumerate() {
                    if caps.name(&format!("r{idx}")).is_some() {
                        return val.clone();
                    }
                }
                caps[0].to_string()
            })
            .into_owned()
        } else {
            text.to_string()
        };

        // 2. Phonetic + fuzzy multi-word sliding-window correction
        if self.fuzzy_matching && !self.fuzzy_targets.is_empty() {
            result = self.apply_fuzzy(&result);
        }

        result
    }

    fn apply_fuzzy(&self, text: &str) -> String {
        let mut tokens: Vec<String> = text.split_whitespace().map(String::from).collect();
        if tokens.is_empty() {
            return text.to_string();
        }

        for target in &self.fuzzy_targets {
            let n_target = target.split_whitespace().count();
            let t_compact = normalize_compact(target);
            let t_compact_len = t_compact.len();
            if n_target == 1 && t_compact_len < 6 {
                continue;
            }

            let window_sizes: Vec<usize> = if n_target == 1 && t_compact_len >= 8 {
                vec![3, 2, 1]
            } else if n_target >= 2 {
                vec![n_target, n_target - 1]
            } else {
                vec![1]
            };

            let mut i = 0;
            let mut new_tokens: Vec<String> = Vec::with_capacity(tokens.len());
            while i < tokens.len() {
                let mut matched = false;
                for &wsize in &window_sizes {
                    if wsize == 0 || i + wsize > tokens.len() {
                        continue;
                    }
                    let window = &tokens[i..i + wsize];
                    let (lead_p, first_core, first_trail) = split_punct(&window[0]);
                    let (last_lead, last_core, mut trail_p) = split_punct(&window[wsize - 1]);

                    let mut core_words: Vec<String> = window.to_vec();
                    if wsize == 1 {
                        core_words[0] = first_core.to_string();
                    } else {
                        core_words[0] = format!("{first_core}{first_trail}");
                        core_words[wsize - 1] = format!("{last_lead}{last_core}");
                    }

                    let candidate = core_words.join(" ").trim().to_string();
                    if candidate.is_empty() {
                        continue;
                    }

                    if candidate == *target || self.protected_outputs.contains(&candidate.to_lowercase()) {
                        if wsize == 1 || candidate.eq_ignore_ascii_case(target) {
                            new_tokens.extend(window.iter().cloned());
                            i += wsize;
                            matched = true;
                            break;
                        }
                        continue;
                    }

                    if n_target == 1 && wsize > 1 {
                        let first_tok = normalize_compact(&core_words[0]);
                        if NO_SWALLOW_LEAD_WORDS.contains(&first_tok.as_str()) {
                            continue;
                        }
                        if core_words.iter().any(|tok| normalize_compact(tok) == t_compact) {
                            continue;
                        }
                    }

                    let c_compact_len = normalize_compact(&candidate).len();
                    let min_len = ((t_compact_len as f64) * 0.65) as usize;
                    let max_len = ((t_compact_len as f64) * 1.45) as usize;
                    if c_compact_len < min_len.max(3) || c_compact_len > max_len {
                        continue;
                    }

                    let score = similarity(&candidate, target);
                    let threshold = if n_target > 1 || wsize > 1 {
                        self.fuzzy_threshold
                    } else {
                        self.fuzzy_threshold.max(0.84)
                    };

                    if score >= threshold {
                        if trail_p == "." && target.ends_with('.') {
                            trail_p = "";
                        }
                        new_tokens.push(format!("{lead_p}{target}{trail_p}"));
                        i += wsize;
                        matched = true;
                        break;
                    }
                }

                if !matched {
                    new_tokens.push(tokens[i].clone());
                    i += 1;
                }
            }
            tokens = new_tokens;
        }

        tokens.join(" ")
    }
}

fn split_punct(s: &str) -> (&str, &str, &str) {
    let start = s
        .find(|c: char| c.is_alphanumeric() || c == '_')
        .unwrap_or(s.len());
    let end = s
        .rfind(|c: char| c.is_alphanumeric() || c == '_')
        .map(|idx| idx + s[idx..].chars().next().map_or(0, char::len_utf8))
        .unwrap_or(start);
    if start >= end {
        ("", s, "")
    } else {
        (&s[..start], &s[start..end], &s[end..])
    }
}

fn normalize_compact(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn normalize_spaced(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_space = false;
        } else if c.is_whitespace() && !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

fn phonetic_key(text: &str) -> String {
    let mut s = normalize_compact(text);
    if s.is_empty() {
        return s;
    }
    for (old, new) in [
        ("ph", "f"),
        ("sh", "s"),
        ("ch", "k"),
        ("ck", "k"),
        ("oo", "u"),
        ("ee", "i"),
        ("ea", "i"),
        ("ou", "u"),
        ("ow", "u"),
        ("kh", "k"),
        ("gh", "g"),
        ("q", "k"),
        ("c", "k"),
        ("z", "s"),
        ("v", "f"),
        ("w", "u"),
        ("y", "i"),
        ("j", "g"),
    ] {
        s = s.replace(old, new);
    }
    // Collapse consecutive duplicate chars
    let mut dedup = String::with_capacity(s.len());
    let mut last: Option<char> = None;
    for ch in s.chars() {
        if Some(ch) != last {
            dedup.push(ch);
            last = Some(ch);
        }
    }
    if dedup.len() > 2 {
        let mut chars = dedup.chars();
        let first = chars.next().unwrap();
        let mut out = String::with_capacity(dedup.len());
        out.push(first);
        for ch in chars {
            if !matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u' | 'h') {
                out.push(ch);
            }
        }
        out
    } else {
        dedup
    }
}

/// Fast normalized Levenshtein similarity in [0.0, 1.0].
fn seq_ratio(a: &str, b: &str) -> f64 {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let total = a_chars.len() + b_chars.len();
    if total == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let dist = prev[b_chars.len()];
    let max_len = a_chars.len().max(b_chars.len());
    1.0 - (dist as f64 / max_len as f64)
}

fn similarity(candidate: &str, target: &str) -> f64 {
    let c_norm = normalize_spaced(candidate);
    let t_norm = normalize_spaced(target);
    if c_norm.is_empty() || t_norm.is_empty() {
        return 0.0;
    }
    if c_norm == t_norm {
        return 1.0;
    }
    let c_compact = normalize_compact(&c_norm);
    let t_compact = normalize_compact(&t_norm);
    if c_compact == t_compact {
        return 0.99;
    }

    let char_ratio = seq_ratio(&c_norm, &t_norm).max(seq_ratio(&c_compact, &t_compact));
    let ph_compact = seq_ratio(&phonetic_key(&c_compact), &phonetic_key(&t_compact));
    let c_ph_spaced: String = c_norm
        .split_whitespace()
        .map(phonetic_key)
        .collect::<Vec<_>>()
        .join(" ");
    let t_ph_spaced: String = t_norm
        .split_whitespace()
        .map(phonetic_key)
        .collect::<Vec<_>>()
        .join(" ");
    let ph_spaced = seq_ratio(&c_ph_spaced, &t_ph_spaced);
    let phon_ratio = ph_compact.max(ph_spaced);

    0.52 * char_ratio + 0.48 * phon_ratio
}
