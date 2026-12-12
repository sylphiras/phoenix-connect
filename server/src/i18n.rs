//! `phoenix i18n check` and `phoenix i18n add <lang>`.
//! Translations live in locales/<lang>/*.json; English is the source of truth.

use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn flatten(prefix: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(&key, v, out);
            }
        }
        Value::String(s) => out.push((prefix.to_owned(), s.clone())),
        other => out.push((prefix.to_owned(), other.to_string())),
    }
}

fn load(path: &Path) -> Result<Vec<(String, String)>> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let v: Value = serde_json::from_str(&text)
        .with_context(|| format!("{} is not valid JSON", path.display()))?;
    let mut out = Vec::new();
    flatten("", &v, &mut out);
    Ok(out)
}

/// ICU placeholders used in a message, e.g. {count} or {name}. Also checks braces balance.
fn placeholders(s: &str) -> Result<BTreeSet<String>, String> {
    let mut depth = 0i32;
    let mut out = BTreeSet::new();
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '{' => {
                depth += 1;
                if depth == 1 {
                    cur.clear();
                }
            }
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return Err("unbalanced }".into());
                }
                if depth == 0 && !cur.is_empty() {
                    out.insert(cur.split(',').next().unwrap_or("").trim().to_owned());
                }
            }
            _ if depth == 1 => cur.push(c),
            _ => {}
        }
    }
    if depth != 0 {
        return Err("unbalanced {".into());
    }
    Ok(out)
}

pub fn check(dir: &Path) -> Result<bool> {
    let en = dir.join("en");
    if !en.is_dir() {
        bail!("{} has no en folder", dir.display());
    }
    let mut ok = true;
    let mut langs: Vec<_> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "overrides")
        .collect();
    langs.sort();
    let en_files: Vec<_> = {
        let mut v: Vec<_> = fs::read_dir(&en)?
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".json"))
            .collect();
        v.sort();
        v
    };
    for lang in &langs {
        let mut missing = 0;
        let mut problems = Vec::new();
        for file in &en_files {
            let src = load(&en.join(file))?;
            let path = dir.join(lang).join(file);
            if !path.exists() {
                missing += src.len();
                continue;
            }
            let tr = match load(&path) {
                Ok(t) => t,
                Err(e) => {
                    problems.push(format!("{e:#}"));
                    continue;
                }
            };
            for (k, en_text) in &src {
                match tr.iter().find(|(tk, _)| tk == k) {
                    None => missing += 1,
                    Some((_, t)) => match (placeholders(en_text), placeholders(t)) {
                        (_, Err(e)) => problems.push(format!("{file}: {k}: {e}")),
                        (Ok(a), Ok(b)) if a != b => problems.push(format!(
                            "{file}: {k}: placeholders differ (English has {:?}, {lang} has {:?})",
                            a, b
                        )),
                        _ => {}
                    },
                }
            }
            for (k, _) in &tr {
                if !src.iter().any(|(sk, _)| sk == k) {
                    problems.push(format!("{file}: {k}: not in English (unused)"));
                }
            }
        }
        let total: usize = en_files
            .iter()
            .map(|f| load(&en.join(f)).map(|v| v.len()).unwrap_or(0))
            .sum();
        let done = total.saturating_sub(missing);
        let pct = if total == 0 { 100 } else { done * 100 / total };
        println!(
            "{lang:<8} {pct:>3}% translated ({done}/{total}), {} problem(s)",
            problems.len()
        );
        for p in &problems {
            println!("         - {p}");
        }
        if !problems.is_empty() {
            ok = false;
        }
    }
    Ok(ok)
}

pub fn add(dir: &Path, lang: &str) -> Result<()> {
    let valid = !lang.is_empty()
        && lang.len() <= 16
        && lang
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        bail!("Language codes look like fr, pt-BR or zh-Hant.");
    }
    let target = dir.join(lang);
    if target.exists() {
        bail!("{} already exists.", target.display());
    }
    fs::create_dir_all(&target)?;
    for entry in fs::read_dir(dir.join("en"))? {
        let entry = entry?;
        if entry.path().extension().and_then(|e| e.to_str()) == Some("json") {
            fs::copy(entry.path(), target.join(entry.file_name()))?;
        }
    }
    println!(
        "Created {} from English. Translate the JSON files, then run `phoenix i18n check`.",
        target.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::placeholders;

    #[test]
    fn icu_placeholders() {
        let p =
            placeholders("{count, plural, one {# member} other {# members}} in {server}").unwrap();
        assert!(p.contains("count") && p.contains("server"));
        assert!(placeholders("broken {name").is_err());
    }
}
