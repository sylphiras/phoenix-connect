//! Message components (buttons and select menus) and modal text inputs, in Discord's JSON shape.
//! Apps send them; people click them, which creates a component interaction.

use crate::error::{ApiError, ApiResult};
use serde_json::{json, Map, Value};

pub const ACTION_ROW: u64 = 1;
pub const BUTTON: u64 = 2;
pub const STRING_SELECT: u64 = 3;
pub const TEXT_INPUT: u64 = 4;
pub const USER_SELECT: u64 = 5;
pub const ROLE_SELECT: u64 = 6;
pub const MENTIONABLE_SELECT: u64 = 7;
pub const CHANNEL_SELECT: u64 = 8;

/// Button style 5 opens a link instead of sending an interaction.
pub const LINK_STYLE: u64 = 5;

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::bad(format!("Invalid components: {}", msg.into()))
}

fn text(v: &Value, key: &str, max: usize, required: bool) -> ApiResult<Option<String>> {
    match v.get(key) {
        None | Some(Value::Null) if !required => Ok(None),
        Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= max => Ok(Some(s.clone())),
        Some(Value::String(s)) if s.is_empty() && !required => Ok(None),
        _ => Err(bad(format!("\"{key}\" must be text of 1 to {max} characters"))),
    }
}

fn int(v: &Value, key: &str, min: u64, max: u64) -> ApiResult<Option<u64>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(n) => match n.as_u64() {
            Some(n) if (min..=max).contains(&n) => Ok(Some(n)),
            _ => Err(bad(format!("\"{key}\" must be between {min} and {max}"))),
        },
    }
}

fn emoji(v: &Value) -> ApiResult<Option<Value>> {
    match v.get("emoji") {
        None | Some(Value::Null) => Ok(None),
        Some(e) => {
            let mut out = Map::new();
            if let Some(id) = e.get("id").and_then(Value::as_str) {
                if crate::ids::parse(id).is_none() {
                    return Err(bad("bad emoji id"));
                }
                out.insert("id".into(), json!(id));
            }
            if let Some(name) = e.get("name").and_then(Value::as_str) {
                out.insert("name".into(), json!(name.chars().take(64).collect::<String>()));
            }
            if e.get("animated").and_then(Value::as_bool) == Some(true) {
                out.insert("animated".into(), json!(true));
            }
            if out.is_empty() {
                return Err(bad("emoji needs a name or id"));
            }
            Ok(Some(Value::Object(out)))
        }
    }
}

fn put(out: &mut Map<String, Value>, key: &str, v: Option<impl Into<Value>>) {
    if let Some(v) = v {
        out.insert(key.into(), v.into());
    }
}

fn button(b: &Value, ids: &mut Vec<String>) -> ApiResult<Value> {
    let style = int(b, "style", 1, 6)?.ok_or_else(|| bad("buttons need a style (1 to 5)"))?;
    let mut out = Map::new();
    out.insert("type".into(), json!(BUTTON));
    out.insert("style".into(), json!(style));
    put(&mut out, "label", text(b, "label", 80, false)?);
    put(&mut out, "emoji", emoji(b)?);
    if b.get("disabled").and_then(Value::as_bool) == Some(true) {
        out.insert("disabled".into(), json!(true));
    }
    if style == LINK_STYLE {
        let url = text(b, "url", 512, true)?.unwrap();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(bad("link buttons need an http(s) url"));
        }
        out.insert("url".into(), json!(url));
    } else if style == 6 {
        return Err(bad("premium buttons aren't used on Phoenix (everything is free)"));
    } else {
        let id = text(b, "custom_id", 100, true)?.unwrap();
        ids.push(id.clone());
        out.insert("custom_id".into(), json!(id));
    }
    if !out.contains_key("label") && !out.contains_key("emoji") {
        return Err(bad("buttons need a label or an emoji"));
    }
    Ok(Value::Object(out))
}

fn select(s: &Value, kind: u64, ids: &mut Vec<String>) -> ApiResult<Value> {
    let mut out = Map::new();
    out.insert("type".into(), json!(kind));
    let id = text(s, "custom_id", 100, true)?.unwrap();
    ids.push(id.clone());
    out.insert("custom_id".into(), json!(id));
    put(&mut out, "placeholder", text(s, "placeholder", 150, false)?);
    let min = int(s, "min_values", 0, 25)?.unwrap_or(1);
    let max = int(s, "max_values", 1, 25)?.unwrap_or(1);
    if min > max {
        return Err(bad("min_values can't be more than max_values"));
    }
    out.insert("min_values".into(), json!(min));
    out.insert("max_values".into(), json!(max));
    if s.get("disabled").and_then(Value::as_bool) == Some(true) {
        out.insert("disabled".into(), json!(true));
    }
    if kind == STRING_SELECT {
        let opts = s.get("options").and_then(Value::as_array).ok_or_else(|| bad("string selects need options"))?;
        if opts.is_empty() || opts.len() > 25 {
            return Err(bad("selects have 1 to 25 options"));
        }
        if (max as usize) > opts.len() {
            return Err(bad("max_values is more than the number of options"));
        }
        let mut seen = std::collections::HashSet::new();
        let mut list = Vec::new();
        for o in opts {
            let mut m = Map::new();
            m.insert("label".into(), json!(text(o, "label", 100, true)?.unwrap()));
            let value = text(o, "value", 100, true)?.unwrap();
            if !seen.insert(value.clone()) {
                return Err(bad("option values must be different"));
            }
            m.insert("value".into(), json!(value));
            put(&mut m, "description", text(o, "description", 100, false)?);
            put(&mut m, "emoji", emoji(o)?);
            if o.get("default").and_then(Value::as_bool) == Some(true) {
                m.insert("default".into(), json!(true));
            }
            list.push(Value::Object(m));
        }
        out.insert("options".into(), Value::Array(list));
    }
    if kind == CHANNEL_SELECT {
        if let Some(types) = s.get("channel_types").and_then(Value::as_array) {
            let t: Vec<u64> = types.iter().filter_map(Value::as_u64).filter(|t| *t < 32).collect();
            out.insert("channel_types".into(), json!(t));
        }
    }
    Ok(Value::Object(out))
}

/// Check and normalize message components. Returns the JSON to store, or None when empty.
pub fn clean_message_components(v: &Value) -> ApiResult<Option<String>> {
    let rows = match v {
        Value::Null => return Ok(None),
        Value::Array(rows) => rows,
        _ => return Err(bad("must be a list of action rows")),
    };
    if rows.is_empty() {
        return Ok(None);
    }
    if rows.len() > 5 {
        return Err(bad("up to 5 action rows"));
    }
    let mut ids = Vec::new();
    let mut out = Vec::new();
    for row in rows {
        if row.get("type").and_then(Value::as_u64) != Some(ACTION_ROW) {
            return Err(bad("the top level must be action rows (type 1)"));
        }
        let items = row.get("components").and_then(Value::as_array).ok_or_else(|| bad("action rows need components"))?;
        if items.is_empty() {
            return Err(bad("action rows can't be empty"));
        }
        let kinds: Vec<u64> = items.iter().map(|c| c.get("type").and_then(Value::as_u64).unwrap_or(0)).collect();
        let cleaned: Vec<Value> = if kinds.iter().all(|k| *k == BUTTON) {
            if items.len() > 5 {
                return Err(bad("up to 5 buttons per row"));
            }
            items.iter().map(|b| button(b, &mut ids)).collect::<Result<_, _>>()?
        } else if items.len() == 1 && matches!(kinds[0], STRING_SELECT | USER_SELECT | ROLE_SELECT | MENTIONABLE_SELECT | CHANNEL_SELECT) {
            vec![select(&items[0], kinds[0], &mut ids)?]
        } else {
            return Err(bad("a row holds up to 5 buttons or one select menu"));
        };
        out.push(json!({ "type": ACTION_ROW, "components": cleaned }));
    }
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    if sorted.len() != ids.len() {
        return Err(bad("custom_id values must be different"));
    }
    Ok(Some(Value::Array(out).to_string()))
}

/// Check a modal: a title, a custom_id, and 1 to 5 rows each holding one text input.
pub fn clean_modal(v: &Value) -> ApiResult<Value> {
    let title = text(v, "title", 45, true)?.unwrap();
    let custom_id = text(v, "custom_id", 100, true)?.unwrap();
    let rows = v.get("components").and_then(Value::as_array).ok_or_else(|| bad("modals need components"))?;
    if rows.is_empty() || rows.len() > 5 {
        return Err(bad("modals have 1 to 5 text inputs"));
    }
    let mut out = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for row in rows {
        let input = match row.get("type").and_then(Value::as_u64) {
            Some(ACTION_ROW) => row.get("components").and_then(Value::as_array).filter(|c| c.len() == 1).map(|c| &c[0]),
            // Discord's newer "label" wrapper (type 18) holds the input in "component".
            Some(18) => row.get("component"),
            _ => None,
        }
        .ok_or_else(|| bad("each modal row holds one text input"))?;
        if input.get("type").and_then(Value::as_u64) != Some(TEXT_INPUT) {
            return Err(bad("modals only support text inputs here"));
        }
        let mut m = Map::new();
        m.insert("type".into(), json!(TEXT_INPUT));
        let id = text(input, "custom_id", 100, true)?.unwrap();
        if !ids.insert(id.clone()) {
            return Err(bad("custom_id values must be different"));
        }
        m.insert("custom_id".into(), json!(id));
        m.insert("style".into(), json!(int(input, "style", 1, 2)?.unwrap_or(1)));
        let label = text(input, "label", 45, false)?.or(text(row, "label", 45, false)?).ok_or_else(|| bad("text inputs need a label"))?;
        m.insert("label".into(), json!(label));
        let min = int(input, "min_length", 0, 4000)?;
        let max = int(input, "max_length", 1, 4000)?;
        if let (Some(a), Some(b)) = (min, max) {
            if a > b {
                return Err(bad("min_length can't be more than max_length"));
            }
        }
        put(&mut m, "min_length", min);
        put(&mut m, "max_length", max);
        m.insert("required".into(), json!(input.get("required").and_then(Value::as_bool).unwrap_or(true)));
        put(&mut m, "value", text(input, "value", 4000, false)?);
        put(&mut m, "placeholder", text(input, "placeholder", 100, false)?);
        out.push(json!({ "type": ACTION_ROW, "components": [Value::Object(m)] }));
    }
    Ok(json!({ "title": title, "custom_id": custom_id, "components": out }))
}

/// Find a clickable component by custom_id.
pub fn find<'a>(components: &'a Value, custom_id: &str) -> Option<&'a Value> {
    components.as_array()?.iter().find_map(|row| {
        row.get("components")?
            .as_array()?
            .iter()
            .find(|c| c.get("custom_id").and_then(Value::as_str) == Some(custom_id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_components() {
        let ok = json!([{ "type": 1, "components": [
            { "type": 2, "style": 1, "label": "Yes", "custom_id": "yes" },
            { "type": 2, "style": 5, "label": "Docs", "url": "https://example.com" }
        ]}, { "type": 1, "components": [
            { "type": 3, "custom_id": "pick", "options": [{ "label": "A", "value": "a" }, { "label": "B", "value": "b" }], "max_values": 2 }
        ]}]);
        let out: Value = serde_json::from_str(&clean_message_components(&ok).unwrap().unwrap()).unwrap();
        assert_eq!(out[1]["components"][0]["max_values"], 2);
        assert!(find(&out, "pick").is_some() && find(&out, "nope").is_none());
        let dup = json!([{ "type": 1, "components": [
            { "type": 2, "style": 1, "label": "A", "custom_id": "x" }, { "type": 2, "style": 2, "label": "B", "custom_id": "x" }
        ]}]);
        assert!(clean_message_components(&dup).is_err());
        let js = json!([{ "type": 1, "components": [{ "type": 2, "style": 5, "label": "x", "url": "javascript:alert(1)" }]}]);
        assert!(clean_message_components(&js).is_err());
        let mixed = json!([{ "type": 1, "components": [{ "type": 2, "style": 1, "label": "A", "custom_id": "a" }, { "type": 3, "custom_id": "s", "options": [{ "label": "x", "value": "x" }] }]}]);
        assert!(clean_message_components(&mixed).is_err());
        assert_eq!(clean_message_components(&json!([])).unwrap(), None);
    }

    #[test]
    fn checks_modals() {
        let m = json!({ "title": "Feedback", "custom_id": "fb", "components": [
            { "type": 1, "components": [{ "type": 4, "custom_id": "text", "label": "What's up?", "style": 2, "max_length": 500 }] }
        ]});
        let out = clean_modal(&m).unwrap();
        assert_eq!(out["components"][0]["components"][0]["required"], true);
        assert!(clean_modal(&json!({ "title": "x", "custom_id": "y", "components": [] })).is_err());
    }
}
