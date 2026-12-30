//! Messages API de Claude: traduce el historial de formato OpenAI y lee su SSE.

use super::{checked, events, Error, SecretFilter, ToolCall, MAX_TOOL_CALLS};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io::Read};

/// Los modelos que siempre razonan gastan parte del límite antes de responder.
const MAX_TOKENS: u32 = 16_000;

/// El historial no guarda bloques `thinking`: el prompt de sistema cambia al reanudar y
/// la API permite omitirlos todos, pero rechaza los que ya no cuadran.
pub(crate) fn request(model: &str, messages: &[Value], tools: &[Value]) -> Value {
    let mut system = String::new();
    let mut turns = Vec::<Value>::new();
    for message in messages {
        let text = message["content"].as_str().unwrap_or_default();
        let (role, mut blocks) = match message["role"].as_str() {
            Some("system") => {
                system.push_str(text);
                continue;
            }
            // todos los resultados de un turno van en un mismo mensaje `user`
            Some("tool") => (
                "user",
                vec![
                    json!({"type":"tool_result","tool_use_id":message["tool_call_id"],"content":text}),
                ],
            ),
            Some(role) => (
                if role == "assistant" { role } else { "user" },
                (!text.is_empty())
                    .then(|| json!({"type":"text","text":text}))
                    .into_iter()
                    .collect(),
            ),
            None => continue,
        };
        for call in message["tool_calls"].as_array().into_iter().flatten() {
            let input = call["function"]["arguments"]
                .as_str()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            blocks.push(json!({"type":"tool_use","id":call["id"],"name":call["function"]["name"],"input":input}));
        }
        if blocks.is_empty() {
            continue;
        }
        match turns.last_mut() {
            Some(last) if last["role"] == role => {
                if let Some(content) = last["content"].as_array_mut() {
                    content.extend(blocks);
                }
            }
            _ => turns.push(json!({"role":role,"content":blocks})),
        }
    }
    let mut request = json!({"model":model,"max_tokens":MAX_TOKENS,"messages":turns,"stream":true});
    if !system.is_empty() {
        request["system"] = json!(system);
    }
    if tools.is_empty() {
        // la API exige declarar las herramientas que ya aparecen en el historial
        let used: std::collections::BTreeSet<&str> = messages
            .iter()
            .flat_map(|m| m["tool_calls"].as_array().into_iter().flatten())
            .filter_map(|call| call["function"]["name"].as_str())
            .collect();
        if !used.is_empty() {
            request["tool_choice"] = json!({"type":"none"});
            request["tools"] = used
                .into_iter()
                .map(|name| json!({"name":name,"input_schema":{"type":"object"}}))
                .collect();
        }
    } else {
        request["tools"] = tools
            .iter()
            .map(|tool| {
                let function = &tool["function"];
                json!({"name":function["name"],"description":function["description"],
                    "input_schema":function["parameters"]})
            })
            .collect();
    }
    request
}

pub(crate) fn stream_turn(
    body: &mut dyn Read,
    key: Option<&[u8]>,
    tools: bool,
    delta: &mut dyn FnMut(&str) -> bool,
) -> Result<Vec<ToolCall>, Error> {
    let mut filter = SecretFilter::new(key);
    let mut calls = BTreeMap::<u64, ToolCall>::new();
    let mut stop = String::new();
    let mut ended = false;
    events(body, |event| {
        let value: Value = serde_json::from_str(event).map_err(|_| Error::Protocol)?;
        let index = value["index"].as_u64().unwrap_or(0);
        match value["type"].as_str() {
            Some("error") => return Err(Error::Protocol),
            Some("content_block_start") => {
                let block = &value["content_block"];
                if tools && block["type"] == "tool_use" && calls.len() < MAX_TOOL_CALLS {
                    let field = |name: &str, limit: usize| {
                        block[name]
                            .as_str()
                            .filter(|text| text.len() <= limit)
                            .map(str::to_owned)
                            .ok_or(Error::Protocol)
                    };
                    calls.insert(
                        index,
                        ToolCall {
                            id: field("id", 128)?,
                            name: field("name", 64)?,
                            arguments: String::new(),
                            extra: Value::Null,
                        },
                    );
                }
            }
            Some("content_block_delta") => {
                if let Some(text) = value["delta"]["text"].as_str() {
                    filter.push(text, delta)?;
                } else if let (Some(part), Some(call)) = (
                    value["delta"]["partial_json"].as_str(),
                    calls.get_mut(&index),
                ) {
                    if call.arguments.len() + part.len() > 8192 {
                        return Err(Error::Protocol);
                    }
                    call.arguments.push_str(part);
                }
            }
            Some("message_delta") => {
                if let Some(reason) = value["delta"]["stop_reason"].as_str() {
                    stop = reason.to_owned();
                }
            }
            Some("message_stop") => {
                ended = true;
                return Ok(false);
            }
            _ => {}
        }
        Ok(true)
    })?;
    if stop == "refusal" {
        return Err(Error::Refused);
    }
    if !ended || stop.is_empty() {
        return Err(Error::Protocol);
    }
    // una llamada cortada por `max_tokens` no se ejecuta
    if stop != "tool_use" {
        return Ok(Vec::new());
    }
    for call in calls.values_mut() {
        if call.arguments.is_empty() {
            call.arguments.push_str("{}");
        }
    }
    checked(calls.into_values().collect(), filter.key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sse(events: &[Value]) -> String {
        events
            .iter()
            .map(|e| format!("event: x\ndata: {e}\n\n"))
            .collect()
    }

    fn read(data: &str, key: Option<&[u8]>) -> Result<(String, Vec<ToolCall>), Error> {
        let mut text = String::new();
        let calls = stream_turn(&mut data.as_bytes(), key, true, &mut |part| {
            text.push_str(part);
            true
        })?;
        Ok((text, calls))
    }

    fn turn(input: &str, stop: &str) -> String {
        sse(&[
            json!({"type":"message_start","message":{}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"mm"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Voy"}}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"create_page","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":input}}),
            json!({"type":"message_delta","delta":{"stop_reason":stop}}),
            json!({"type":"message_stop"}),
        ])
    }

    #[test]
    fn reads_text_and_tool_calls_only_when_the_model_stopped_to_use_them() {
        let (text, calls) = read(&turn("{\"name\":\"A\"}", "tool_use"), None).unwrap();
        assert_eq!(text, "Voy");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "create_page");
        assert_eq!(calls[0].arguments, "{\"name\":\"A\"}");
        assert!(read(&turn("{\"na", "max_tokens"), None)
            .unwrap()
            .1
            .is_empty());
        assert!(matches!(
            read(&turn("{}", "refusal"), None),
            Err(Error::Refused)
        ));
        assert!(matches!(
            read(&turn("{\"name\":\"abc123\"}", "tool_use"), Some(b"abc123")),
            Err(Error::Protocol)
        ));
        let cut = turn("{}", "tool_use").replace("message_stop", "ping");
        assert!(matches!(read(&cut, None), Err(Error::Protocol)));
    }

    #[test]
    fn translates_the_history_to_the_messages_api() {
        let body = request(
            "m",
            &[
                json!({"role":"system","content":"reglas"}),
                json!({"role":"user","content":"crea dos"}),
                json!({"role":"assistant","content":"","tool_calls":[
                    {"id":"a","type":"function","function":{"name":"create_page","arguments":"{\"name\":\"A\"}"}},
                    {"id":"b","type":"function","function":{"name":"create_page","arguments":"roto"}}]}),
                json!({"role":"tool","tool_call_id":"a","content":"ok"}),
                json!({"role":"tool","tool_call_id":"b","content":"no"}),
            ],
            &[
                json!({"type":"function","function":{"name":"create_page","description":"d","parameters":{"type":"object"}}}),
            ],
        );
        assert_eq!(body["system"], "reglas");
        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
        let turns = body["messages"].as_array().unwrap();
        assert_eq!(turns.len(), 3);
        assert_eq!(turns[1]["content"][0]["input"]["name"], "A");
        assert_eq!(turns[1]["content"][1]["input"], json!({}));
        assert_eq!(turns[2]["content"].as_array().unwrap().len(), 2);
        assert_eq!(turns[2]["content"][1]["tool_use_id"], "b");
        // sin herramientas que ofrecer, las del historial siguen declaradas y prohibidas
        let capped = request(
            "m",
            &[
                json!({"role":"assistant","content":"","tool_calls":[{"id":"a","function":{"name":"run_dax","arguments":"{}"}}]}),
            ],
            &[],
        );
        assert_eq!(capped["tools"][0]["name"], "run_dax");
        assert_eq!(capped["tool_choice"]["type"], "none");
    }

    #[test]
    fn the_messages_path_selects_this_protocol() {
        let policy = pq_m::NetworkPolicy::default();
        for (base, claude) in [
            ("https://api.anthropic.com/v1/messages", true),
            ("https://api.anthropic.com/v1", true),
            ("http://127.0.0.1:9/v1/messages", true),
            ("http://127.0.0.1:9/v1", false),
        ] {
            let base = crate::base_url(base).unwrap();
            let provider = crate::OpenAi::new(&base, "m", None, &policy);
            assert_eq!(provider.anthropic(), claude, "{base}");
        }
    }
}
