//! T3 Code up to 0.0.45, which nobody can update in a closed network. It keeps the same things in other shapes, so its answers are turned into
//! the shapes of today, and our commands into those that it knows. What it does not have is refused, and never guessed.

use super::{Answer, T3Api, OTHER_VERSION};
use classroom_core::{time, Time};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const SHELL: &str = "/api/orchestration/shell";
const THREADS: &str = "/api/orchestration/threads/";
/// So many prompts of a chat are read. Earlier ones do not matter to us, and a chat can be long.
const TURNS: &str = "?turnLimit=3";
/// It does not say how much a chat has grown. Whoever works is read again after this time.
const AGAIN: Time = 5 * time::SECOND;
/// T3 Code cuts a command here without a word.
const CUT_AT: usize = 400;
pub const NO_SIDE_CHATS: &str = "This version of T3 Code has no side chats.";

/// The list or a chat, as T3 Code of today gives them. Its address is the one of today, too.
pub fn get(api: &T3Api, path: &str) -> Result<Answer, String> {
    let plain = path.split('?').next().unwrap_or_default();
    if plain == SHELL {
        return turned(api.raw("GET", SHELL, "")?, |answer| shell(&answer, time::now()));
    }
    let id = plain.strip_prefix(THREADS).and_then(|rest| rest.strip_suffix("/bounded")).ok_or(OTHER_VERSION)?;
    turned(api.raw("GET", &format!("{THREADS}{id}{TURNS}"), "")?, |answer| chat(&answer["thread"]))
}

fn turned(answer: Answer, turn: impl Fn(Value) -> Value) -> Result<Answer, String> {
    if answer.status != 200 {
        return Ok(answer);
    }
    let old = serde_json::from_str(&answer.text).map_err(|_| "T3 Code gave an answer that is no JSON.")?;
    Ok(Answer { text: turn(old).to_string(), mark: String::new(), ..answer })
}

/// The command as this T3 Code knows it.
pub fn command(api: &T3Api, new: &Value) -> Result<Value, String> {
    let mut old = json!({ "commandId": new["commandId"], "threadId": new["threadId"], "createdAt": time::format(time::now()) });
    let mut take = |names: &[&str]| names.iter().for_each(|name| old[*name] = new[*name].clone());
    match string(new, "type") {
        "message.dispatch" => {
            // It wants to hear with each message what Claude may do. That stays as the person has set it.
            let thread = string(new, "threadId");
            let answer = api.raw("GET", &format!("{THREADS}{}?turnLimit=1", escaped(thread)), "")?;
            let known: Value = serde_json::from_str(&answer.text).unwrap_or_default();
            let modes = ["runtimeMode", "interactionMode"].map(|name| (name, &known["thread"][name]));
            if answer.status != 200 || modes.iter().any(|(_, mode)| !mode.is_string()) {
                return Err(format!("T3 Code answered with {}.", answer.status));
            }
            modes.into_iter().for_each(|(name, mode)| old[name] = mode.clone());
            if new["deliveryIntent"] == "restart" {
                // It has no way to do both at once.
                let stop = json!({ "type": "thread.turn.interrupt", "commandId": format!("{}-stop", string(new, "commandId")), "threadId": thread, "createdAt": old["createdAt"] });
                api.ask("orchestration.dispatchCommand", crate::json::Json::parse(&stop.to_string())?)?;
            }
            old["type"] = "thread.turn.start".into();
            old["message"] = json!({ "messageId": new["messageId"], "role": "user", "text": new["text"], "attachments": [] });
            if new["sourcePlanRef"].is_object() {
                old["sourceProposedPlan"] = new["sourcePlanRef"].clone();
            }
        }
        "runtime-request.respond" => {
            let (kind, answer) = if new["decision"].is_string() { ("thread.approval.respond", "decision") } else { ("thread.user-input.respond", "answers") };
            take(&["requestId", answer]);
            old["type"] = kind.into();
        }
        "thread.settle" | "thread.delete" => take(&["type"]),
        "thread.unsettle" => take(&["type", "reason"]),
        "thread.runtime-mode.set" => take(&["type", "runtimeMode"]),
        "run.interrupt" => old["type"] = "thread.turn.interrupt".into(),
        "thread.interaction-mode.set" => take(&["type", "interactionMode"]),
        "thread.create" => take(&["type", "projectId", "title", "runtimeMode", "interactionMode", "branch", "worktreePath", "modelSelection"]),
        "thread.fork" => return Err(NO_SIDE_CHATS.into()),
        _ => return Err(OTHER_VERSION.into()),
    }
    Ok(old)
}

fn string<'a>(from: &'a Value, name: &str) -> &'a str {
    from[name].as_str().unwrap_or_default()
}

fn list<'a>(from: &'a Value, name: &str) -> &'a [Value] {
    from[name].as_array().map_or(&[], Vec::as_slice)
}

/// For the path of an address.
fn escaped(id: &str) -> String {
    id.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn status(thread: &Value, waits: bool) -> &'static str {
    let session = string(&thread["session"], "status");
    match string(&thread["latestTurn"], "state") {
        _ if waits => "waiting",
        // A new turn has begun, and the last one is still the one in the list.
        _ if session == "starting" => "starting",
        "" if session == "running" => "running",
        "" => "idle",
        "interrupted" => "interrupted",
        "error" => "failed",
        // It ended without a word: its Claude is gone.
        "running" if matches!(session, "" | "stopped" | "interrupted") => "interrupted",
        "running" if session == "error" => "failed",
        "running" => "running",
        // Its agents in the background still work, and Claude goes on when they are done.
        _ if session == "running" || thread["backgroundLiveness"] == "working" => "running",
        _ => "completed",
    }
}

fn thread_monitors(old: &Value) -> bool {
    old["backgroundLiveness"] == "monitoring"
}

/// `now` only says when somebody who works is read again.
fn shell(old: &Value, now: Time) -> Value {
    let thread = |old: &Value| {
        let waits = old["hasPendingApprovals"] == true || old["hasPendingUserInput"] == true;
        let (status, turn) = (status(old, waits), &old["latestTurn"]);
        let mut new = Map::new();
        for name in ["id", "projectId", "title", "modelSelection", "interactionMode", "worktreePath", "updatedAt", "archivedAt", "settledOverride", "hasActionableProposedPlan"] {
            new.insert(name.into(), old[name].clone());
        }
        let more = json!({ "status": status, "latestRunId": turn["turnId"], "latestRunRequestedAt": turn["requestedAt"], "latestRunCompletedAt": turn["completedAt"],
            "lastError": old["session"]["lastError"], "pendingRuntimeRequest": if waits { json!({ "status": "pending" }) } else { Value::Null },
            "itemCount": if matches!(status, "running" | "starting") { now / AGAIN } else { 0 } });
        new.extend(more.as_object().cloned().unwrap_or_default());
        if thread_monitors(old) {
            // It says no more than that something runs.
            new.insert("pendingBackgroundTasks".into(), json!([{ "taskId": "monitoring", "kind": "monitor" }]));
        }
        Value::Object(new)
    };
    json!({ "snapshotSequence": old["snapshotSequence"], "projects": old["projects"], "archivedThreads": [],
        "threads": old["threads"].as_array().map(|all| all.iter().map(thread).collect::<Vec<_>>()) })
}

/// What Claude has done with one tool. T3 Code tells it in several steps, and the last ones can come in any order.
struct Tool<'a> {
    first: &'a Value,
    end: Option<&'a Value>,
    name: &'a str,
    detail: &'a str,
    command: &'a str,
}

/// A chat, as far as this T3 Code tells it.
fn chat(old: &Value) -> Value {
    let steps = || list(old, "activities").iter().map(|a| (string(a, "kind"), a, &a["payload"]));
    // What it could not deliver was asked by a Claude that is gone.
    let is_over = |id: &str| steps().find(|(kind, _, p)| string(p, "requestId") == id && (kind.ends_with(".resolved") || kind.ends_with(".respond.failed"))).map(|(_, a, _)| a);
    let (mut tools, mut order): (HashMap<&str, Tool>, Vec<&str>) = Default::default();
    // An agent's own steps would look like those of its Claude.
    for (kind, step, p) in steps().filter(|(kind, _, p)| kind.starts_with("tool.") && p["agentId"].is_null() && p["parentToolUseId"].is_null()) {
        let call = string(p, "toolCallId");
        if call.is_empty() || !matches!(kind, "tool.started" | "tool.updated" | "tool.completed") {
            continue;
        }
        let tool = tools.entry(call).or_insert_with(|| {
            order.push(call);
            Tool { first: step, end: None, name: "", detail: "", command: "" }
        });
        for (old, new) in [(&mut tool.name, string(&p["data"], "toolName")), (&mut tool.command, string(&p["data"], "command")), (&mut tool.detail, string(p, "detail"))] {
            if !new.is_empty() {
                *old = new;
            }
        }
        if kind == "tool.completed" {
            tool.end = Some(step);
        }
    }
    let mut items: Vec<(Time, Value)> = Vec::new();
    let at = |step: &Value| time::parse(string(step, "createdAt")).unwrap_or_default();
    let is_claude = old["session"]["providerName"] == "claudeAgent";
    let is_alive = matches!(string(&old["session"], "status"), "running" | "ready");
    for message in list(old, "messages") {
        let kind = match string(message, "role") {
            "user" => "user_message",
            "assistant" => "assistant_message",
            _ => continue,
        };
        items.push((at(message), json!({ "id": message["id"], "messageId": message["id"], "type": kind, "text": message["text"],
            "status": if message["streaming"] == true { "running" } else { "completed" }, "startedAt": message["createdAt"], "completedAt": message["updatedAt"] })));
    }
    for call in &order {
        let Some(mut item) = tools.get(call).and_then(Tool::item) else { continue };
        item["id"] = (*call).into();
        item["nativeItemRef"] = json!({ "nativeId": call });
        items.push((tools.get(call).map_or(0, |tool| at(tool.first)), item));
    }
    let (mut requests, mut plan, mut used) = (Vec::new(), None, Value::Null);
    for (kind, step, p) in steps() {
        let id = string(p, "requestId");
        let mut ask = |more: Value, call: &str| {
            let end = is_over(id);
            let mut item = json!({ "id": step["id"], "requestId": id, "status": if end.is_some() { "completed" } else { "waiting" }, "startedAt": step["createdAt"],
                "completedAt": end.map(|end| &end["createdAt"]) });
            more.as_object().into_iter().flatten().for_each(|(name, value)| item[name] = value.clone());
            items.push((at(step), item));
            requests.push(json!({ "id": id, "status": if end.is_some() { "resolved" } else { "pending" }, "createdAt": step["createdAt"],
                "responseCapability": { "type": if is_alive { "live" } else { "none" } }, "nativeRequestRef": { "nativeId": call } }));
            end.is_none()
        };
        match kind {
            "approval.requested" if !id.is_empty() => {
                let detail = string(p, "detail");
                let command = detail.strip_prefix("Bash: ").filter(|_| is_claude && p["requestKind"] == "command");
                // Several can run at once. Then nobody says which one it is.
                let mut open = order.iter().filter(|call| tools.get(**call).is_some_and(|tool| tool.end.is_none() && tool.name == "Bash" && tool.command.is_empty()));
                let call = match (open.next(), open.next()) {
                    (Some(call), None) => call,
                    _ => id,
                };
                let what = json!({ "type": "approval_request", "requestKind": p["requestKind"], "prompt": command.unwrap_or(detail), "appName": p["appName"], "options": p["options"] });
                let is_open = ask(what, if command.is_some() { call } else { "" });
                // The card may only offer "Allow" below the whole command, and one of this length can have been cut.
                if let Some(command) = command.filter(|c| is_open && c.encode_utf16().count() < CUT_AT) {
                    items.push((at(step), json!({ "id": call, "type": "command_execution", "status": "pending", "input": command, "startedAt": step["createdAt"],
                        "nativeItemRef": { "nativeId": call } })));
                }
            }
            "user-input.requested" if !id.is_empty() => _ = ask(json!({ "type": "user_input_request", "questions": p["questions"] }), ""),
            "turn.plan.updated" => {
                let state = |step: &Value| if step["status"] == "inProgress" { "running".into() } else { step["status"].clone() };
                let steps: Vec<Value> = list(p, "plan").iter().map(|s| json!({ "text": s["step"], "status": state(s) })).collect();
                plan = Some((at(step), json!({ "id": format!("plan-{}", string(step, "turnId")), "type": "todo_list", "steps": steps, "status": "completed",
                    "startedAt": step["createdAt"], "updatedAt": step["createdAt"] })));
            }
            "context-window.updated" => used = p.clone(),
            _ => {}
        }
    }
    items.extend(plan);
    for plan in list(old, "proposedPlans").iter().filter(|p| p["implementedAt"].is_null()) {
        items.push((at(plan), json!({ "id": plan["id"], "type": "proposed_plan", "planId": plan["id"], "markdown": plan["planMarkdown"], "startedAt": plan["createdAt"] })));
    }
    items.sort_by_key(|(at, _)| *at);
    let waits = requests.iter().any(|r| r["status"] == "pending" && r["responseCapability"]["type"] == "live");
    let turn = &old["latestTurn"];
    let run = json!({ "id": turn["turnId"], "status": status(old, waits), "completedAt": turn["completedAt"] });
    json!({ "projection": { "thread": { "runtimeMode": old["runtimeMode"] }, "runs": if turn["turnId"].is_string() { vec![run] } else { Vec::new() }, "runtimeRequests": requests, "messages": [],
        "providerTurns": [{ "tokenUsage": used }], "visibleTurnItems": items.into_iter().map(|(_, item)| json!({ "item": item })).collect::<Vec<_>>() } })
}

impl Tool<'_> {
    /// None: not known yet what it does, or something else tells it better.
    fn item(&self) -> Option<Value> {
        let kind = string(&self.first["payload"], "itemType");
        let words = self.detail.strip_prefix(self.name).and_then(|rest| rest.strip_prefix(": ")).unwrap_or(self.detail);
        if words == "{}" || matches!(self.name, "TodoWrite" | "AskUserQuestion" | "ExitPlanMode") {
            return None;
        }
        let of = |name: &str| member(words, name).map_or(Value::Null, Value::String);
        let mut item = match kind {
            "command_execution" => json!({ "type": kind, "input": if self.command.is_empty() { words } else { self.command } }),
            "file_change" => json!({ "type": kind, "fileName": of("file_path"), "operation": if self.name == "Write" { "create" } else { "update" } }),
            "web_search" => json!({ "type": kind, "patterns": [of("query")] }),
            _ if self.name.is_empty() => return None,
            "collab_agent_tool_call" => json!({ "type": "dynamic_tool", "toolName": self.name, "input": { "description": words } }),
            _ => {
                // A long input is cut, but it begins with what matters.
                let known = || ["file_path", "pattern", "path", "url", "query", "description", "skill"].iter().filter_map(|name| Some(((*name).to_owned(), member(words, name)?.into()))).collect();
                let input = serde_json::from_str(words).ok().filter(Value::is_object).unwrap_or_else(|| Value::Object(known()));
                json!({ "type": "dynamic_tool", "toolName": self.name, "input": input })
            }
        };
        let end = |name: &str| self.end.map_or(Value::Null, |end| end[name].clone());
        let status = match self.end.map(|end| string(&end["payload"], "status")) {
            None => "running",
            Some("failed" | "declined") => "failed",
            Some(_) => "completed",
        };
        (item["status"], item["startedAt"], item["completedAt"]) = (status.into(), self.first["createdAt"].clone(), end("createdAt"));
        Some(item)
    }
}

/// A text in the JSON of an input whose end can be missing.
fn member(json: &str, name: &str) -> Option<String> {
    let (_, rest) = json.split_once(&format!("\"{name}\":"))?;
    serde_json::Deserializer::from_str(rest).into_iter::<String>().next()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: &str, session: &str, more: Value) -> Value {
        let mut row = json!({ "id": "t", "latestTurn": { "turnId": "u", "state": state }, "session": { "status": session, "lastError": "529" } });
        more.as_object().into_iter().flatten().for_each(|(name, value)| row[name] = value.clone());
        shell(&json!({ "threads": [row] }), 1_000_000)["threads"][0].clone()
    }

    #[test]
    fn everybody_has_the_status_of_today() {
        for (state, session, more, wanted) in [("running", "running", json!({}), "running"), ("completed", "ready", json!({}), "completed"), ("completed", "running", json!({}), "running"),
            ("completed", "ready", json!({ "backgroundLiveness": "working" }), "running"), ("completed", "ready", json!({ "backgroundLiveness": "monitoring" }), "completed"),
            ("error", "error", json!({}), "failed"), ("interrupted", "ready", json!({}), "interrupted"), ("running", "stopped", json!({}), "interrupted"), ("running", "error", json!({}), "failed"),
            ("completed", "stopped", json!({}), "completed"), ("running", "running", json!({ "hasPendingUserInput": true }), "waiting"), ("", "starting", json!({}), "starting"), ("", "", json!({}), "idle")] {
            let new = row(state, session, more);
            assert_eq!((wanted, "u", "529"), (string(&new, "status"), string(&new, "latestRunId"), string(&new, "lastError")), "{state} {session}");
            assert_eq!(wanted == "waiting", !new["pendingRuntimeRequest"].is_null());
        }
        // Nothing of that is certain.
        for bad in [json!(null), json!([]), json!({ "threads": 5 }), json!({ "threads": [null, 5, {}] })] {
            shell(&bad, 0);
        }
        assert!(shell(&json!({ "error": "x" }), 0)["threads"].is_null(), "that is no list without chats");
    }

    fn items(session: &str, activities: Value) -> (Vec<Value>, Vec<Value>) {
        let whole = chat(&json!({ "session": { "status": session, "providerName": "claudeAgent" }, "latestTurn": { "turnId": "u", "state": "running" }, "activities": activities }));
        let whole = &whole["projection"];
        (list(whole, "visibleTurnItems").iter().map(|v| v["item"].clone()).collect(), list(whole, "runtimeRequests").to_vec())
    }

    fn step(kind: &str, payload: Value) -> Value {
        json!({ "id": format!("e-{kind}"), "kind": kind, "createdAt": "2026-12-29T13:41:05.827Z", "turnId": "u", "payload": payload })
    }

    #[test]
    fn tools_are_known_although_their_input_is_cut() {
        let tool = |call: &str, kind: &str, name: &str, detail: &str| step("tool.completed", json!({ "itemType": kind, "toolCallId": call, "status": "completed", "detail": detail, "data": { "toolName": name } }));
        let (items, _) = items("running", json!([tool("1", "file_change", "Edit", r#"Edit: {"file_path":"/srv/\"a\".rs","old_string":"one..."#), tool("2", "web_search", "WebSearch", r#"WebSearch: {"query":"rust"}"#),
            tool("3", "dynamic_tool_call", "Read", r#"Read: {"file_path":"/x/b.md","limit":5}"#), tool("4", "dynamic_tool_call", "Grep", r#"Grep: {"pattern":"foo","path":"/sr..."#),
            tool("5", "file_change", "TodoWrite", "TodoWrite: {}"), tool("6", "command_execution", "Bash", "Bash: {}"), tool("7", "dynamic_tool_call", "", "x"), step("tool.completed", json!({})),
            step("tool.completed", json!({ "itemType": "command_execution", "toolCallId": "8", "detail": "Bash: ls", "parentToolUseId": "7", "data": { "toolName": "Bash" } })),
            step("turn.plan.updated", json!({ "plan": [{ "step": "Look", "status": "completed" }, { "step": "Fix", "status": "inProgress" }] }))]));
        let of = |name: &str| items.iter().map(|i| i[name].clone()).filter(|v| !v.is_null()).collect::<Vec<_>>();
        assert_eq!(vec![json!("file_change"), json!("web_search"), json!("dynamic_tool"), json!("dynamic_tool"), json!("todo_list")], of("type"));
        assert_eq!((vec![json!("/srv/\"a\".rs")], vec![json!(["rust"])]), (of("fileName"), of("patterns")));
        assert_eq!(vec![json!({ "file_path": "/x/b.md", "limit": 5 }), json!({ "pattern": "foo" })], of("input"));
        assert_eq!(vec![json!([{ "text": "Look", "status": "completed" }, { "text": "Fix", "status": "running" }])], of("steps"));
    }

    #[test]
    fn only_a_whole_command_can_be_allowed() {
        let ask = |kind: &str, detail: &str| step("approval.requested", json!({ "requestId": "r", "requestKind": kind, "detail": detail }));
        let command = |activities: Value| {
            let (items, _) = items("running", activities);
            items.iter().find(|i| i["type"] == "command_execution").map(|i| (string(i, "input").to_owned(), string(i, "id").to_owned()))
        };
        assert_eq!(Some(("ls -la".into(), "r".into())), command(json!([ask("command", "Bash: ls -la")])));
        assert_eq!(None, command(json!([ask("command", &format!("Bash: {}", "x".repeat(CUT_AT)))])), "nobody knows what follows");
        assert_eq!(None, command(json!([ask("command", "ls -la")])), "another AI can cut it anywhere");
        assert_eq!(None, command(json!([ask("file-change", "Edit: {\"file_path\":\"a\"}")])));
        // The call itself, but only if there is no doubt.
        let start = |call: &str| step("tool.started", json!({ "itemType": "command_execution", "toolCallId": call, "detail": "Bash: {}", "data": { "toolName": "Bash" } }));
        assert_eq!(Some(("ls".into(), "toolu_1".into())), command(json!([start("toolu_1"), ask("command", "Bash: ls")])));
        assert_eq!(Some(("ls".into(), "r".into())), command(json!([start("toolu_1"), start("toolu_2"), ask("command", "Bash: ls")])));
    }

    #[test]
    fn a_request_is_over_when_it_was_answered_or_its_claude_is_gone() {
        let ask = || step("user-input.requested", json!({ "requestId": "r", "questions": [{ "id": "q", "question": "Which?" }] }));
        let state = |session: &str, activities: Value| items(session, activities).1.iter().map(|r| (string(r, "status").to_owned(), string(&r["responseCapability"], "type").to_owned())).collect::<Vec<_>>();
        assert_eq!(vec![("pending".to_owned(), "live".to_owned())], state("running", json!([ask()])));
        assert_eq!(vec![("pending".to_owned(), "none".to_owned())], state("stopped", json!([ask()])));
        for end in ["user-input.resolved", "provider.user-input.respond.failed"] {
            assert_eq!(vec![("resolved".to_owned(), "live".to_owned())], state("running", json!([ask(), step(end, json!({ "requestId": "r" }))])));
        }
        assert!(state("running", json!([null, 5, step("approval.requested", json!({}))])).is_empty());
    }
}
