//! Normalisation of what a connector declares about a binding: who it is, what it can do and
//! which engine runs it.
use serde_json::{json, Map, Value};

use super::util::field;

const CAPABILITIES: [&str; 5] = [
    "deliver",
    "inspectInbound",
    "working",
    "endOfTurn",
    "sessionIdentity",
];
const ROUTES: [&str; 4] = [
    "cursor-editor-bridge",
    "cursor-editor-view",
    "cursor-cli-persist",
    "cursor-cli",
];

/// The descriptive part of a registration, already clipped and normalised.
pub(super) struct Declaration {
    pub(super) harness: String,
    pub(super) inbound: Option<Value>,
    pub(super) capabilities: Value,
    pub(super) engine: Option<Value>,
    /// How the app shows the agent: its name and logo (`agent`).
    pub(super) agent: Option<Value>,
    pub(super) route: Option<String>,
}
impl Declaration {
    pub(super) fn parse(data: &Value) -> Self {
        let route = field(data, "route");
        Self {
            harness: data
                .get("harness")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown")
                .chars()
                .take(40)
                .collect(),
            inbound: data.get("inbound").filter(|v| v.is_object()).cloned(),
            capabilities: capabilities(data.get("capabilities"), data.get("experimental")),
            engine: engine(data.get("engine")),
            route: ROUTES.contains(&route).then(|| route.into()),
            agent: agent(data.get("agent")),
        }
    }
}

/// The largest logo a registration's agent keeps: one larger is dropped, and the app shows its generic mark.
const LOGO_LIMIT: usize = 16 * 1024;

/// How the app shows the binding's agent, as its connector declares it (`agent: {name, logo}`): passed through,
/// never judged against a list of agents. A name that is not text is dropped, a long one clipped; a logo is kept
/// only as an SVG document or a PNG data URL within [`LOGO_LIMIT`]. The app checks it again before it draws it.
fn agent(value: Option<&Value>) -> Option<Value> {
    let obj = value?.as_object()?;
    let mut out = Map::new();
    if let Some(name) = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.insert(
            "name".into(),
            json!(name.chars().take(60).collect::<String>()),
        );
    }
    if let Some(logo) = obj.get("logo").and_then(Value::as_str).filter(|logo| {
        logo.len() <= LOGO_LIMIT
            && (logo.trim_start().starts_with("<svg") || logo.starts_with("data:image/png;base64,"))
    }) {
        out.insert("logo".into(), json!(logo));
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

pub(super) fn engine(value: Option<&Value>) -> Option<Value> {
    let obj = value?.as_object()?;
    let mut out = Map::new();
    for key in ["model", "effort", "thinking"] {
        if let Some(v) = obj
            .get(key)
            .filter(|v| !v.is_null() && v.as_str() != Some(""))
        {
            out.insert(
                key.into(),
                json!(v
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string())
                    .chars()
                    .take(60)
                    .collect::<String>()),
            );
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

fn capabilities(value: Option<&Value>, experimental: Option<&Value>) -> Value {
    let mut result = Map::new();
    for key in CAPABILITIES {
        let status = value
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .filter(|s| ["supported", "unsupported"].contains(s))
            .unwrap_or("unknown");
        result.insert(key.into(), json!(status));
    }
    let marked = experimental
        .or_else(|| value.and_then(|v| v.get("experimental")))
        .and_then(Value::as_array);
    if let Some(marked) = marked {
        let names: Vec<&str> = CAPABILITIES
            .into_iter()
            .filter(|key| {
                result[*key] == "supported" && marked.iter().any(|v| v.as_str() == Some(key))
            })
            .collect();
        if !names.is_empty() {
            result.insert("experimental".into(), json!(names));
        }
    }
    Value::Object(result)
}
