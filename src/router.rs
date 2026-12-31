//! Deterministic voice command router with natural search phrasing, custom actions, and smart URLs.

use crate::config::{CommandsConfig, CustomWordsConfig, Settings};
use regex::{Regex, RegexBuilder};
use std::collections::{HashMap, HashSet};

const COMMON_TLDS: &[&str] = &[
    "com", "org", "net", "io", "ai", "dev", "app", "co", "edu", "gov", "me", "tv", "gg", "xyz",
    "uk", "us", "ca", "de", "fr", "in", "pk", "jp", "au", "info", "biz", "tech", "cloud", "store",
    "site", "online",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteKind {
    OpenUrl,
    LaunchApp,
    TypeText,
    Noop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteResult {
    pub kind: RouteKind,
    pub value: String,
    pub label: String,
    pub is_url_text: bool,
}

impl RouteResult {
    pub fn action_string(&self) -> String {
        let k = match self.kind {
            RouteKind::OpenUrl => "open_url",
            RouteKind::LaunchApp => "launch_app",
            RouteKind::TypeText => "type_text",
            RouteKind::Noop => "noop",
        };
        format!("{k}('{}')", self.value)
    }
}

pub struct CommandRouter {
    pub command_mode_enabled: bool,
    pub url_normalization_enabled: bool,
    sites: HashMap<String, String>,
    apps: HashMap<String, String>,
    snippets: HashMap<String, String>,
    exact_actions: HashMap<String, String>,
    pattern_actions: Vec<(Regex, String, String)>,
    open_prefixes: Vec<String>,
    search_engines: HashMap<String, String>,
    bare_handles: HashSet<String>,

    // Precompiled regexes
    re_polite_lead: Regex,
    re_browser_tail: Regex,
    re_spoken_url: Regex,
    re_standalone_slash: Regex,
    re_search_a1: Option<Regex>,
    re_search_a2: Option<Regex>,
    re_search_a3: Option<Regex>,
    re_search_a4: Regex,
    brand_fixes: Vec<(Regex, &'static str)>,
}

impl CommandRouter {
    pub fn new(cmds: &CommandsConfig, settings: &Settings, cw: &CustomWordsConfig) -> Self {
        let norm_map = |m: &std::collections::BTreeMap<String, String>| -> HashMap<String, String> {
            m.iter()
                .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
                .filter(|(k, v)| !k.is_empty() && !v.is_empty())
                .collect()
        };

        let sites = norm_map(&cmds.sites);
        let apps = norm_map(&cmds.apps);
        let snippets = cmds
            .snippets
            .iter()
            .map(|(k, v)| (k.trim().to_lowercase(), v.clone()))
            .filter(|(k, _)| !k.is_empty())
            .collect();
        let search_engines = norm_map(&cmds.search_engines);

        let mut open_prefixes: Vec<String> = cmds
            .open_prefixes
            .iter()
            .map(|p| p.trim().to_lowercase())
            .filter(|p| !p.is_empty())
            .collect();
        if open_prefixes.is_empty() {
            open_prefixes.push("open".into());
        }
        open_prefixes.sort_by(|a, b| b.len().cmp(&a.len()));

        // Custom actions (exact + `{query}` wildcard patterns)
        let mut exact_actions = HashMap::new();
        let mut pattern_actions = Vec::new();
        let mut raw_actions: Vec<(&String, &String)> = cmds.custom_actions.iter().collect();
        raw_actions.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        for (k, v) in raw_actions {
            let pat_str = collapse_spaces(&k.trim().to_lowercase());
            let target = v.trim().to_string();
            if pat_str.is_empty() || target.is_empty() {
                continue;
            }
            if pat_str.contains("{query}") {
                let escaped_parts: Vec<String> = pat_str.split("{query}").map(regex::escape).collect();
                let rx_str = format!("^{}$", escaped_parts.join("(?P<query>.+?)"));
                if let Ok(re) = RegexBuilder::new(&rx_str).case_insensitive(true).build() {
                    pattern_actions.push((re, target, pat_str));
                }
            } else {
                exact_actions.insert(pat_str, target);
            }
        }

        let bare_handles: HashSet<String> = cw
            .words
            .iter()
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty() && !w.contains(' ') && w.chars().all(|c| !c.is_uppercase()))
            .map(|w| w.to_lowercase())
            .collect();

        let tld_group = COMMON_TLDS.join("|");
        let spoken_url_pat = format!(
            r"^(?:https?://)?(?:www(?:\s*\.|\s+dot)\s*)?([a-z0-9][a-z0-9\-]*(?:\s*(?:\.|dot)\s*[a-z0-9\-]+)*)\s*(?:\.|dot)\s*({tld_group})(?P<path>(?:\s*(?:/|(?:forward\s+)?slash)\s*[a-z0-9._~:?#\[\]@!$&'()*+,;=%\-\s]+)?)$"
        );

        let (re_search_a1, re_search_a2, re_search_a3) = if !search_engines.is_empty() {
            let mut names: Vec<String> = search_engines.keys().cloned().collect();
            names.sort_by(|a, b| b.len().cmp(&a.len()));
            let eng_pat = names.iter().map(|n| regex::escape(n)).collect::<Vec<_>>().join("|");
            (
                RegexBuilder::new(&format!(r"^search\s+({eng_pat})\s+(?:for\s+)?(.+)$"))
                    .case_insensitive(true)
                    .build()
                    .ok(),
                RegexBuilder::new(&format!(
                    r"^(?:search(?:\s+for)?|look\s+up|find)\s+(.+?)\s+(?:on|in)\s+({eng_pat})$"
                ))
                .case_insensitive(true)
                .build()
                .ok(),
                RegexBuilder::new(&format!(r"^({eng_pat})\s+search\s+(?:for\s+)?(.+)$"))
                    .case_insensitive(true)
                    .build()
                    .ok(),
            )
        } else {
            (None, None, None)
        };

        let brand_fixes = [
            (r"\blinked\s+in\b", "linkedin"),
            (r"\bgit\s+hub\b", "github"),
            (r"\byou\s+tube\b", "youtube"),
            (r"\bface\s+book\b", "facebook"),
            (r"\binsta\s+gram\b", "instagram"),
            (r"\bwhats\s+app\b", "whatsapp"),
            (r"\bchat\s+gpt\b", "chatgpt"),
            (r"\bstack\s+overflow\b", "stackoverflow"),
            (r"\bhugging\s+face\b", "huggingface"),
        ]
        .into_iter()
        .map(|(p, r)| (RegexBuilder::new(p).case_insensitive(true).build().unwrap(), r))
        .collect();

        Self {
            command_mode_enabled: settings.command_mode_enabled,
            url_normalization_enabled: settings.url_normalization_enabled,
            sites,
            apps,
            snippets,
            exact_actions,
            pattern_actions,
            open_prefixes,
            search_engines,
            bare_handles,
            re_polite_lead: RegexBuilder::new(r"^(?:(?:hey|ok|okay)\s+)?(?:(?:can|could|would)\s+you\s+)?(?:please\s+)?")
                .case_insensitive(true)
                .build()
                .unwrap(),
            re_browser_tail: RegexBuilder::new(
                r"\s+(?:in\s+(?:a\s+|the\s+)?(?:new\s+tab|browser|chrome|edge|firefox|brave)|on\s+(?:a\s+|the\s+)?browser|please)$",
            )
            .case_insensitive(true)
            .build()
            .unwrap(),
            re_spoken_url: RegexBuilder::new(&spoken_url_pat)
                .case_insensitive(true)
                .build()
                .unwrap(),
            re_standalone_slash: RegexBuilder::new(r"^(?:forward\s+)?slash(?:\s+(?P<rest>.+))?$")
                .case_insensitive(true)
                .build()
                .unwrap(),
            re_search_a1,
            re_search_a2,
            re_search_a3,
            re_search_a4: RegexBuilder::new(r"^search\s+(?:for\s+)?(.+)$")
                .case_insensitive(true)
                .build()
                .unwrap(),
            brand_fixes,
        }
    }

    pub fn route(&self, text: &str) -> RouteResult {
        let raw = text.trim();
        if raw.is_empty() {
            return RouteResult {
                kind: RouteKind::Noop,
                value: String::new(),
                label: "Empty".into(),
                is_url_text: false,
            };
        }

        let cleaned_cmd = clean_for_command(raw);

        // 1. Exact snippet
        if let Some(val) = self.snippets.get(&cleaned_cmd) {
            return RouteResult {
                kind: RouteKind::TypeText,
                value: val.clone(),
                label: format!("Snippet: {val}"),
                is_url_text: false,
            };
        }

        // 2. Voice Commands (Custom Actions, Search Engines, Open Sites/Apps)
        if self.command_mode_enabled {
            if let Some(res) = self.match_command(&cleaned_cmd) {
                return res;
            }
        }

        // 3. Smart URL & /slash path typing
        if self.url_normalization_enabled {
            if let Some(url) = self.normalize_url(raw) {
                return RouteResult {
                    kind: RouteKind::TypeText,
                    label: format!("URL: {url}"),
                    value: url,
                    is_url_text: true,
                };
            }
            if let Some(path) = self.normalize_slash_path(raw) {
                return RouteResult {
                    kind: RouteKind::TypeText,
                    label: format!("Path: {path}"),
                    value: path,
                    is_url_text: true,
                };
            }
        }

        // 4. Standalone lowercase handle (no trailing period)
        let bare = raw.trim_end_matches(|c: char| ".!?,;:".contains(c));
        if self.bare_handles.contains(&bare.to_lowercase()) {
            return RouteResult {
                kind: RouteKind::TypeText,
                label: format!("Handle: {bare}"),
                value: bare.to_string(),
                is_url_text: false,
            };
        }

        // 5. Normal dictation fallback
        RouteResult {
            kind: RouteKind::TypeText,
            value: raw.to_string(),
            label: "Typed".into(),
            is_url_text: false,
        }
    }

    fn build_action_result(target: &str, label: String, query: Option<&str>) -> RouteResult {
        let val = if let Some(q) = query {
            if target.contains("{query}") {
                target.replace("{query}", &url_encode_plus(q.trim()))
            } else {
                target.to_string()
            }
        } else {
            target.to_string()
        };
        let kind = if val.starts_with("http://") || val.starts_with("https://") {
            RouteKind::OpenUrl
        } else {
            RouteKind::LaunchApp
        };
        RouteResult {
            kind,
            value: val,
            label,
            is_url_text: false,
        }
    }

    fn match_command(&self, cleaned: &str) -> Option<RouteResult> {
        let mut candidate = self.re_polite_lead.replace(cleaned, "").trim().to_string();
        for _ in 0..2 {
            let stripped = self.re_browser_tail.replace(&candidate, "").trim().to_string();
            if stripped == candidate {
                break;
            }
            candidate = stripped;
        }

        // 0. User-defined Custom Actions (highest priority)
        if let Some(target) = self.exact_actions.get(&candidate) {
            return Some(Self::build_action_result(
                target,
                format!("Action: {candidate}"),
                None,
            ));
        }
        for (re, target, pat_str) in &self.pattern_actions {
            if let Some(caps) = re.captures(&candidate) {
                if let Some(qm) = caps.name("query") {
                    let q = qm.as_str().trim();
                    if !q.is_empty() {
                        return Some(Self::build_action_result(
                            target,
                            format!("{pat_str}: {q}"),
                            Some(q),
                        ));
                    }
                }
            }
        }

        // A. Natural Search Commands
        if !self.search_engines.is_empty() {
            if let Some(re) = &self.re_search_a1 {
                if let Some(caps) = re.captures(&candidate) {
                    let eng = caps[1].to_lowercase();
                    let q = caps[2].trim();
                    if !q.is_empty() {
                        if let Some(tpl) = self.search_engines.get(&eng) {
                            return Some(RouteResult {
                                kind: RouteKind::OpenUrl,
                                value: tpl.replace("{query}", &url_encode_plus(q)),
                                label: format!("Search {eng}: {q}"),
                                is_url_text: false,
                            });
                        }
                    }
                }
            }
            if let Some(re) = &self.re_search_a2 {
                if let Some(caps) = re.captures(&candidate) {
                    let q = caps[1].trim();
                    let eng = caps[2].to_lowercase();
                    if !q.is_empty() {
                        if let Some(tpl) = self.search_engines.get(&eng) {
                            return Some(RouteResult {
                                kind: RouteKind::OpenUrl,
                                value: tpl.replace("{query}", &url_encode_plus(q)),
                                label: format!("Search {eng}: {q}"),
                                is_url_text: false,
                            });
                        }
                    }
                }
            }
            if let Some(re) = &self.re_search_a3 {
                if let Some(caps) = re.captures(&candidate) {
                    let eng = caps[1].to_lowercase();
                    let q = caps[2].trim();
                    if !q.is_empty() {
                        if let Some(tpl) = self.search_engines.get(&eng) {
                            return Some(RouteResult {
                                kind: RouteKind::OpenUrl,
                                value: tpl.replace("{query}", &url_encode_plus(q)),
                                label: format!("Search {eng}: {q}"),
                                is_url_text: false,
                            });
                        }
                    }
                }
            }
            if let Some(tpl) = self.search_engines.get("google") {
                if let Some(caps) = self.re_search_a4.captures(&candidate) {
                    let q = caps[1].trim();
                    if !q.is_empty() {
                        return Some(RouteResult {
                            kind: RouteKind::OpenUrl,
                            value: tpl.replace("{query}", &url_encode_plus(q)),
                            label: format!("Search google: {q}"),
                            is_url_text: false,
                        });
                    }
                }
            }
        }

        // B. Open / launch prefix commands
        for prefix in &self.open_prefixes {
            if candidate == *prefix {
                return None;
            }
            if let Some(rest) = candidate.strip_prefix(&format!("{prefix} ")) {
                let mut target = rest.trim();
                for art in ["the ", "a ", "an "] {
                    if let Some(stripped) = target.strip_prefix(art) {
                        target = stripped.trim();
                        break;
                    }
                }
                if target.is_empty() {
                    return None;
                }
                if let Some(url) = self.sites.get(target) {
                    return Some(RouteResult {
                        kind: RouteKind::OpenUrl,
                        value: url.clone(),
                        label: format!("Open {target}"),
                        is_url_text: false,
                    });
                }
                let nospace = target.replace(' ', "");
                if let Some(url) = self.sites.get(&nospace) {
                    return Some(RouteResult {
                        kind: RouteKind::OpenUrl,
                        value: url.clone(),
                        label: format!("Open {nospace}"),
                        is_url_text: false,
                    });
                }
                if let Some(app_cmd) = self.apps.get(target) {
                    return Some(RouteResult {
                        kind: RouteKind::LaunchApp,
                        value: app_cmd.clone(),
                        label: format!("Launch {target}"),
                        is_url_text: false,
                    });
                }
                if let Some(norm) = self.normalize_url(target) {
                    let full = if norm.starts_with("http://") || norm.starts_with("https://") {
                        norm.clone()
                    } else {
                        format!("https://{norm}")
                    };
                    return Some(RouteResult {
                        kind: RouteKind::OpenUrl,
                        value: full,
                        label: format!("Open {norm}"),
                        is_url_text: false,
                    });
                }
            }
        }

        None
    }

    pub fn normalize_url(&self, text: &str) -> Option<String> {
        let mut s = collapse_spaces(strip_outer_punct(text));
        if s.is_empty() || s.split_whitespace().count() > 10 {
            return None;
        }
        for (re, rep) in &self.brand_fixes {
            s = re.replace_all(&s, *rep).into_owned();
        }
        let caps = self.re_spoken_url.captures(&s)?;
        let host_raw = &caps[1];
        let tld = caps[2].to_lowercase();
        let path_raw = caps.name("path").map(|m| m.as_str().trim()).unwrap_or("");

        let re_dot = RegexBuilder::new(r"\s*(?:\.|dot)\s*").case_insensitive(true).build().unwrap();
        let host = re_dot.replace_all(host_raw, ".").replace(' ', "").to_lowercase();
        let path = if path_raw.is_empty() {
            String::new()
        } else {
            clean_path_segments(path_raw)
        };
        Some(format!("{host}.{tld}{path}"))
    }

    pub fn normalize_slash_path(&self, text: &str) -> Option<String> {
        let s = collapse_spaces(strip_outer_punct(text));
        if s.is_empty() || s.split_whitespace().count() > 8 {
            return None;
        }
        let caps = self.re_standalone_slash.captures(&s)?;
        let rest = caps.name("rest").map(|m| m.as_str().trim()).unwrap_or("");
        if rest.is_empty() {
            return Some("/".into());
        }
        Some(clean_path_segments(&format!("/{rest}")))
    }
}

fn clean_path_segments(raw_path: &str) -> String {
    let re_slash = RegexBuilder::new(r"\s*(?:forward\s+)?slash\s*").case_insensitive(true).build().unwrap();
    let re_dot = RegexBuilder::new(r"\s+dot\s+").case_insensitive(true).build().unwrap();
    let re_dash = RegexBuilder::new(r"\s+(?:dash|hyphen)\s+").case_insensitive(true).build().unwrap();
    let re_under = RegexBuilder::new(r"\s+underscore\s+").case_insensitive(true).build().unwrap();

    let p = re_slash.replace_all(raw_path, "/");
    let p = re_dot.replace_all(&p, ".");
    let p = re_dash.replace_all(&p, "-");
    let p = re_under.replace_all(&p, "_");

    let segments: Vec<String> = p
        .split('/')
        .map(|seg| {
            seg.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .trim_matches(|c: char| ".,!?;:".contains(c))
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect();

    if segments.is_empty() {
        "/".into()
    } else {
        format!("/{}", segments.join("/"))
    }
}

fn strip_outer_punct(s: &str) -> &str {
    s.trim().trim_matches(|c: char| "\"'.,!?;:…".contains(c))
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_for_command(text: &str) -> String {
    collapse_spaces(strip_outer_punct(text)).to_lowercase()
}

pub fn url_encode_plus(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
