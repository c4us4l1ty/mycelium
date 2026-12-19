//! Structural validation of guest UI documents and host-to-guest events
//! against `docs/protocol/schema/ui-v0.schema.json` and
//! `docs/protocol/schema/event-v0.schema.json`.
//!
//! The schemas are the contract; this module implements the same rules
//! (types, `additionalProperties: false`, `const` ABI tags, string
//! bounds, the id pattern, ranges, and enums) with serde for parsing and
//! explicit checks for everything serde cannot express (lengths in
//! Unicode code points, patterns, cross-field rules, duplicate ids).
//!
//! All values parsed here are untrusted guest/host input. Nothing in this
//! module renders, interprets, or emits markup.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer};

use mycelium_core::{MAX_EVENT_JSON_BYTES, MAX_UI_ELEMENTS, MAX_UI_JSON_BYTES};

fn deserialize_non_null_option_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Some)
}

fn deserialize_non_null_option_u32<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    u32::deserialize(deserializer).map(Some)
}

/// Required `abi` value of a UI envelope (`ui-v0.schema.json`).
pub(crate) const UI_ABI: &str = "mycelium.ui.v0";
/// Required `abi` value of an event (`event-v0.schema.json`).
pub(crate) const EVENT_ABI: &str = "mycelium.event.v0";

/// How an event target maps onto the current UI document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Control {
    Button { disabled: bool },
    Input,
}

/// A parsed UI element; bounds are enforced by [`validate_ui`].
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum UiElement {
    Text {
        text: String,
    },
    Button {
        id: String,
        label: String,
        #[serde(default)]
        disabled: bool,
    },
    Input {
        id: String,
        label: String,
        #[serde(default)]
        input_type: InputType,
        #[serde(default, deserialize_with = "deserialize_non_null_option_string")]
        value: Option<String>,
        #[serde(default, deserialize_with = "deserialize_non_null_option_string")]
        placeholder: Option<String>,
        #[serde(default)]
        required: bool,
        #[serde(default, deserialize_with = "deserialize_non_null_option_u32")]
        max_length: Option<u32>,
    },
}

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InputType {
    #[default]
    Text,
    Email,
    Number,
}

/// A parsed UI envelope; see [`validate_ui`].
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UiEnvelope {
    pub abi: String,
    pub title: String,
    pub elements: Vec<UiElement>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PointerPhase {
    Move,
    Down,
    Up,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum KeyPhase {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LifecycleState {
    Focus,
    Blur,
    Suspend,
    Resume,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// A parsed event; see [`validate_event`].
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum GuestEvent {
    ButtonActivate {
        abi: String,
        target_id: String,
    },
    InputChange {
        abi: String,
        target_id: String,
        value: String,
    },
    Pointer {
        abi: String,
        phase: PointerPhase,
        pointer_id: u32,
        x: u16,
        y: u16,
        button: i32,
        buttons: u32,
    },
    Key {
        abi: String,
        phase: KeyPhase,
        code: String,
        repeat: bool,
        modifiers: Modifiers,
    },
    TextInput {
        abi: String,
        text: String,
    },
    Lifecycle {
        abi: String,
        state: LifecycleState,
    },
}

/// The id rule from the schemas: `^[A-Za-z][A-Za-z0-9_-]*$`, length 1–64.
fn id_is_valid(id: &str) -> bool {
    let len = id.chars().count();
    if len < 1 || len > 64 {
        return false;
    }
    let mut chars = id.chars();
    let first = chars.next().expect("length checked above");
    first.is_ascii_alphabetic() && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn chars_in_range(s: &str, min: usize, max: usize) -> bool {
    let len = s.chars().count();
    len >= min && len <= max
}

fn field_err(field: &str, msg: &str) -> String {
    format!("{field}: {msg}")
}

/// Validate a parsed UI envelope against `ui-v0.schema.json`.
///
/// On success returns the raw JSON document together with the control
/// map used to resolve later event targets.
pub(crate) fn validate_ui(
    json: &str,
    envelope: &UiEnvelope,
) -> Result<(String, HashMap<String, Control>), String> {
    if json.len() > MAX_UI_JSON_BYTES {
        return Err(format!(
            "UI document of {} bytes exceeds the {} byte limit",
            json.len(),
            MAX_UI_JSON_BYTES
        ));
    }
    if envelope.abi != UI_ABI {
        return Err(format!("unsupported UI abi `{}`", envelope.abi));
    }
    if !chars_in_range(&envelope.title, 1, 120) {
        return Err(field_err("title", "must be 1-120 characters"));
    }
    if envelope.elements.len() > MAX_UI_ELEMENTS {
        return Err(format!(
            "elements: {} entries exceed the {MAX_UI_ELEMENTS} limit",
            envelope.elements.len()
        ));
    }
    let mut controls = HashMap::new();
    for element in &envelope.elements {
        match element {
            UiElement::Text { text } => {
                if text.chars().count() > 4096 {
                    return Err(field_err("text", "must be at most 4096 characters"));
                }
            }
            UiElement::Button {
                id,
                label,
                disabled,
            } => {
                if !id_is_valid(id) {
                    return Err(field_err(
                        "id",
                        "must match ^[A-Za-z][A-Za-z0-9_-]*$ (1-64 chars)",
                    ));
                }
                if !chars_in_range(label, 1, 256) {
                    return Err(field_err("label", "must be 1-256 characters"));
                }
                if controls
                    .insert(
                        id.clone(),
                        Control::Button {
                            disabled: *disabled,
                        },
                    )
                    .is_some()
                {
                    return Err(format!("duplicate element id `{id}`"));
                }
            }
            UiElement::Input {
                id,
                label,
                input_type: _,
                value,
                placeholder,
                required: _,
                max_length,
            } => {
                if !id_is_valid(id) {
                    return Err(field_err(
                        "id",
                        "must match ^[A-Za-z][A-Za-z0-9_-]*$ (1-64 chars)",
                    ));
                }
                if !chars_in_range(label, 1, 256) {
                    return Err(field_err("label", "must be 1-256 characters"));
                }
                if let Some(value) = value {
                    if value.chars().count() > 4096 {
                        return Err(field_err("value", "must be at most 4096 characters"));
                    }
                }
                if let Some(placeholder) = placeholder {
                    if placeholder.chars().count() > 256 {
                        return Err(field_err("placeholder", "must be at most 256 characters"));
                    }
                }
                if let Some(max_length) = max_length {
                    if !(1..=4096).contains(max_length) {
                        return Err(field_err("max_length", "must be between 1 and 4096"));
                    }
                }
                if controls.insert(id.clone(), Control::Input).is_some() {
                    return Err(format!("duplicate element id `{id}`"));
                }
            }
        }
    }
    Ok((json.to_string(), controls))
}

/// Validate a parsed event against `event-v0.schema.json` and resolve
/// its target (if any) against the current UI control map.
pub(crate) fn validate_event(
    event: &GuestEvent,
    controls: &HashMap<String, Control>,
) -> Result<(), String> {
    let abi = match event {
        GuestEvent::ButtonActivate { abi, .. }
        | GuestEvent::InputChange { abi, .. }
        | GuestEvent::Pointer { abi, .. }
        | GuestEvent::Key { abi, .. }
        | GuestEvent::TextInput { abi, .. }
        | GuestEvent::Lifecycle { abi, .. } => abi,
    };
    if abi != EVENT_ABI {
        return Err(format!("unsupported event abi `{abi}`"));
    }
    match event {
        GuestEvent::ButtonActivate { target_id, .. } => {
            if !id_is_valid(target_id) {
                return Err(field_err("target_id", "invalid control id"));
            }
            match controls.get(target_id) {
                None => Err(format!("stale target id `{target_id}`")),
                Some(Control::Button { disabled: true }) => {
                    Err(format!("button `{target_id}` is disabled"))
                }
                Some(Control::Button { disabled: false }) => Ok(()),
                Some(Control::Input) => {
                    Err(format!("target `{target_id}` is an input, not a button"))
                }
            }
        }
        GuestEvent::InputChange {
            target_id, value, ..
        } => {
            if !id_is_valid(target_id) {
                return Err(field_err("target_id", "invalid control id"));
            }
            if value.chars().count() > 4096 {
                return Err(field_err("value", "must be at most 4096 characters"));
            }
            match controls.get(target_id) {
                None => Err(format!("stale target id `{target_id}`")),
                Some(Control::Input) => Ok(()),
                Some(Control::Button { .. }) => {
                    Err(format!("target `{target_id}` is a button, not an input"))
                }
            }
        }
        GuestEvent::Pointer {
            button, buttons, ..
        } => {
            if !(-1..=4).contains(button) {
                return Err(field_err("button", "must be between -1 and 4"));
            }
            if *buttons > 31 {
                return Err(field_err("buttons", "must be between 0 and 31"));
            }
            Ok(())
        }
        GuestEvent::Key { code, .. } => {
            if !chars_in_range(code, 1, 32) {
                return Err(field_err("code", "must be 1-32 characters"));
            }
            Ok(())
        }
        GuestEvent::TextInput { text, .. } => {
            if text.chars().count() > 4096 {
                return Err(field_err("text", "must be at most 4096 characters"));
            }
            Ok(())
        }
        GuestEvent::Lifecycle { .. } => Ok(()),
    }
}

/// Convenience: parse + validate a UI document in one step.
pub(crate) fn parse_and_validate_ui(
    json: &str,
) -> Result<(String, HashMap<String, Control>), String> {
    if json.len() > MAX_UI_JSON_BYTES {
        return Err(format!(
            "UI document of {} bytes exceeds the {} byte limit",
            json.len(),
            MAX_UI_JSON_BYTES
        ));
    }
    let envelope: UiEnvelope =
        serde_json::from_str(json).map_err(|error| format!("UI JSON: {error}"))?;
    validate_ui(json, &envelope)
}

/// Convenience: parse + validate an event in one step.
pub(crate) fn parse_and_validate_event(
    json: &str,
    controls: &HashMap<String, Control>,
) -> Result<(), String> {
    if json.len() > MAX_EVENT_JSON_BYTES {
        return Err(format!(
            "event of {} bytes exceeds the {} byte limit",
            json.len(),
            MAX_EVENT_JSON_BYTES
        ));
    }
    let event: GuestEvent =
        serde_json::from_str(json).map_err(|error| format!("event JSON: {error}"))?;
    validate_event(&event, controls)
}

#[cfg(test)]
mod tests {
    use super::parse_and_validate_ui;

    #[test]
    fn optional_input_fields_may_be_omitted() {
        let json = r#"{"abi":"mycelium.ui.v0","title":"Form","elements":[{"type":"input","id":"name","label":"Name"}]}"#;
        assert!(parse_and_validate_ui(json).is_ok());
    }

    #[test]
    fn optional_input_fields_reject_null() {
        for field in ["value", "placeholder", "max_length"] {
            let json = format!(
                r#"{{"abi":"mycelium.ui.v0","title":"Form","elements":[{{"type":"input","id":"name","label":"Name","{field}":null}}]}}"#
            );
            assert!(
                parse_and_validate_ui(&json).is_err(),
                "field {field} must reject null"
            );
        }
    }
}
