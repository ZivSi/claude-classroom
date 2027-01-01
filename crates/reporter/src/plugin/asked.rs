//! What a Claude in T3 Code asks the person, for its card: may it do this, or a question with choices. The answer goes back as from the windows of
//! T3 Code. Nobody can allow what the card does not show as a whole, and it is never allowed for longer than this once.

use super::room::lock;
use crate::json::Json;
use crate::plugin_t3::Key;
use crate::t3_api::{self, T3Api};
use crate::{asks, hook_translator, local_files, plugin_t3};
use classroom_core::room_state::Reply;
use classroom_core::{text, time, Ask, Time, GO_ON};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Requests that a page has shown and that are not answered, and those that were answered here.
const KEEP: usize = 64;
const MAX_ID: usize = 2000;
const AUTO_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 250 });
const MAX_QUESTIONS: usize = 10;
const MAX_OPTIONS: usize = 40;
/// One question or choice.
const MAX_WORDS: usize = 4000;
/// What the person can write to one question.
const MAX_OWN: usize = 2000;
/// T3 Code writes this where it has cut something off.
const CUT: &str = "truncated for transport";

pub const NOT_NOW: &str = "T3 Code does not answer. The question comes back by itself.";
pub const CHANGED: &str = "Look at it once more, and then click again.";
pub const OVER: &str = "This was answered already.";
pub const NOT_TAKEN: &str = "T3 Code did not take it. Answer in the chat.";
pub const UNSURE: &str = "T3 Code does not answer. Click once more: it cannot count twice.";
const NO_AUTO: &str = "T3 Code did not switch to Auto here. Claude goes on, and asks again.";
const INCOMPLETE: &str = "Something is not answered yet.";

/// Where the chat is.
pub enum Way {
    Here { session: String, folders: Vec<PathBuf> },
    There(T3Api),
}

impl Way {
    /// The names that our reports have for these calls: a hook that asks does not know the one of Claude Code.
    pub fn calls(&self, ids: &[String]) -> Vec<String> {
        let Way::Here { session, folders } = self else { return Vec::new() };
        let known = ids.iter().filter_map(|id| local_files::tool_input(folders, session, id));
        known.map(|(tool, input)| hook_translator::call_id(&tool, Json::parse(&input).ok().as_ref())).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Question {
    /// Of T3 Code, as it came.
    id: String,
    title: String,
    words: String,
    /// What T3 Code wants to hear, the words, and what they mean.
    options: Vec<(String, String, String)>,
    many: bool,
    own: bool,
    must: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    /// All that it would do: names and texts. None: not all of it is known.
    May(Option<Vec<(String, String)>>),
    Questions(Vec<Question>),
    /// A plan that is ready: its id and all of it.
    Plan(String, String),
    /// Only T3 Code itself has the right place for the answer.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
struct Request {
    id: String,
    /// Which tool, or a few words.
    about: String,
    why: String,
    /// What Claude wrote last in this turn: the question alone does not say what it is about.
    before: String,
    what: What,
    /// The chat is not in Auto yet, so that can be offered.
    can_auto: bool,
}

struct Shown {
    key: String,
    request: Request,
    /// So many others wait in the same chat.
    others: usize,
    at: Time,
}

#[derive(Default)]
struct Memory {
    shown: VecDeque<Shown>,
    answered: VecDeque<String>,
}

/// How an answer went, for the room.
pub struct Done {
    /// Another request still waits, so only the oldest question is over.
    pub others: bool,
    /// When all that waited was read.
    pub at: Time,
    pub words: Option<&'static str>,
}

#[derive(Default)]
pub struct Asked {
    /// T3 Code's key for this computer. One at a time.
    key: Mutex<Key>,
    memory: Mutex<Memory>,
}

impl Asked {
    /// The oldest request of a chat as JSON for the card. None: nothing waits.
    pub fn show(&self, key: &str, thread: &str, way: &Way) -> Result<Option<String>, String> {
        let at = time::now();
        // T3 Code can still name one for a moment that was answered here.
        let answered = lock(&self.memory).answered.clone();
        let oldest = self.with(way, |api| oldest(api, thread, way, &answered))?;
        let mut memory = lock(&self.memory);
        memory.shown.retain(|s| s.key != key);
        let Some((request, others)) = oldest else { return Ok(None) };
        let page = request.for_page(others);
        memory.shown.push_back(Shown { key: key.to_owned(), request, others, at });
        if memory.shown.len() > KEEP {
            memory.shown.pop_front();
        }
        Ok(Some(page))
    }

    /// All that waits in a chat: the id of the request, and the call that it is about, if T3 Code knows it.
    pub fn pending(&self, thread: &str, way: &Way) -> Result<Vec<(String, String)>, String> {
        self.with(way, |api| {
            let projection = projection(api, thread)?;
            let asks = open_requests(&projection).into_iter().map(|r| (string(&r, "id").to_owned(), string(&r["nativeRequestRef"], "nativeId").to_owned()));
            Ok(asks.chain(plan(&projection).map(|plan| (plan.id, String::new()))).collect())
        })
    }

    /// Only an answer to what the card has shown. The error is for the person, and `log` gets what T3 Code said.
    pub fn answer(
        &self, key: &str, thread: &str, way: &Way, id: &str, (allow, replies): (Option<bool>, &[Reply]), log: &dyn Fn(&str),
    ) -> Result<Done, &'static str> {
        let (more, plan, others, at) = {
            let memory = lock(&self.memory);
            let shown = memory.shown.iter().find(|s| s.key == key && s.request.id == id).ok_or(CHANGED)?;
            let plan = if let What::Plan(id, text) = &shown.request.what { Some((id.clone(), text.clone())) } else { None };
            (shown.request.answer(allow, replies)?, plan, shown.others > 0, shown.at)
        };
        let done = |words| {
            self.is_over(id);
            Done { others, at, words }
        };
        // What T3 Code refuses, it refuses with a new key as well.
        let send = |api: &T3Api| match &plan {
            Some((plan, text)) => plugin_t3::build(api, thread, plan, text),
            None => plugin_t3::respond(api, thread, id, &more),
        };
        let result = self.with(way, |api| match send(api) {
            Err(problem) if !["(401)", "(403)", t3_api::NOT_REACHED].iter().any(|key_or_way| problem.contains(key_or_way)) => Ok(Err(problem)),
            other => other.map(Ok),
        });
        let problem = match result.and_then(|done| done) {
            Ok(()) => return Ok(done(None)),
            Err(problem) => problem,
        };
        // It can repeat what the person wrote, or what Claude wants to do.
        if problem.starts_with(t3_api::NO_ANSWER) || problem.starts_with(t3_api::NOT_REACHED) {
            log(&problem);
            return Err(UNSURE);
        }
        log("T3 Code did not take an answer");
        match self.with(way, |api| waiting(api, thread)) {
            Ok(all) if plan.is_none() && !all.iter().any(|r| r["id"] == id) => Ok(done(Some(OVER))),
            _ => Err(NOT_TAKEN),
        }
    }

    /// Switches the chat to Auto. T3 Code does that only between two turns, so Claude is stopped, and then goes on: it asks for the same step again,
    /// and Claude Code decides about it. However this ends, it does not stand still afterwards.
    pub fn auto(&self, key: &str, thread: &str, way: &Way, id: &str, log: &dyn Fn(&str)) -> Result<Done, &'static str> {
        let at = lock(&self.memory).shown.iter().find(|s| s.key == key && s.request.id == id && s.request.can_auto).map(|s| s.at).ok_or(CHANGED)?;
        let unsure = |problem: String| {
            log(&problem);
            UNSURE
        };
        let is_lost = |problem: &str| problem.starts_with(t3_api::NO_ANSWER) || problem.starts_with(t3_api::NOT_REACHED);
        let now = self.with(way, |api| projection(api, thread)).map_err(unsure)?;
        let run = list(&now, "runs").last().unwrap_or(&Value::Null);
        if open_requests(&now).iter().any(|r| r["id"] == id) {
            self.with(way, |api| plugin_t3::stop(api, thread, string(run, "id"))).map_err(|problem| if is_lost(&problem) { unsure(problem) } else { NOT_TAKEN })?;
        } else if mode(&now) != "auto" && run["status"] != "interrupted" {
            // Neither the one that a click before this one has stopped.
            self.is_over(id);
            return Ok(Done { others: false, at, words: Some(OVER) });
        }
        // It takes a moment until T3 Code counts the turn as over.
        let mut set = if mode(&now) == "auto" { Ok(()) } else { Err(String::new()) };
        for i in 0..20 {
            if set.is_ok() {
                break;
            }
            if i > 0 {
                std::thread::sleep(AUTO_AGAIN);
            }
            set = self.with(way, |api| plugin_t3::set_auto(api, thread));
            if set.as_ref().is_err_and(|problem| is_lost(problem)) {
                break;
            }
        }
        if let Err(problem) = &set {
            log(problem);
        }
        // The same one counts once, so a second click cannot send it twice.
        self.with(way, |api| plugin_t3::say_to(api, thread, GO_ON, &format!("auto {id}"), false)).map_err(unsure)?;
        self.is_over(id);
        Ok(Done { others: false, at, words: set.err().map(|_| NO_AUTO) })
    }

    fn is_over(&self, id: &str) {
        let mut memory = lock(&self.memory);
        memory.shown.retain(|s| s.request.id != id);
        memory.answered.push_back(id.to_owned());
        if memory.answered.len() > KEEP {
            memory.answered.pop_front();
        }
    }

    /// The latest messages of a chat as JSON for the page.
    pub fn chat(&self, thread: &str, way: &Way) -> Result<String, String> {
        self.with(way, |api| Ok(json!(super::chat::messages(&projection(api, thread)?)).to_string()))
    }

    /// The key for this computer that T3 Code has just taken, and the list of its chats.
    pub fn here(&self) -> Result<(T3Api, Value), String> {
        self.with(&Way::Here { session: String::new(), folders: Vec::new() }, |api| Ok((api.clone(), super::remote::shell(api)?)))
    }

    /// Only the key for this computer, for somebody who needs it for long: meanwhile the cards can have it too.
    pub fn key(&self) -> Result<T3Api, String> {
        self.key_at(&local_files::t3_home())
    }

    /// T3 Code says in one word whether it still takes it. Without that, a start of T3 Code or a sleep of the computer would be noticed too late.
    fn key_at(&self, t3_home: &Path) -> Result<T3Api, String> {
        let take = |api: &T3Api| {
            let (status, answer) = api.http("GET", "/api/auth/session", "")?;
            let is_good = status == 200 && serde_json::from_str::<Value>(&answer).is_ok_and(|answer| answer["authenticated"] == true);
            if is_good { Ok(api.clone()) } else { Err(format!("T3 Code did not take our key ({status}).")) }
        };
        lock(&self.key).with(t3_home, take)?.ok_or_else(|| format!("{}: it is not open", t3_api::NOT_REACHED))
    }

    fn with<T>(&self, way: &Way, work: impl Fn(&T3Api) -> Result<T, String>) -> Result<T, String> {
        match way {
            Way::There(api) => work(api),
            Way::Here { .. } => lock(&self.key).with(&local_files::t3_home(), work)?
                .ok_or_else(|| format!("{}: it is not open", t3_api::NOT_REACHED)),
        }
    }
}

fn string<'a>(from: &'a Value, name: &str) -> &'a str {
    from[name].as_str().unwrap_or_default()
}

fn list<'a>(from: &'a Value, name: &str) -> &'a [Value] {
    from[name].as_array().map_or(&[], Vec::as_slice)
}

/// For the eyes of the person: hidden characters are seen.
fn seen(text: &str) -> String {
    Ask::visible(text)
}

/// What Claude may do there without asking.
fn mode(projection: &Value) -> &str {
    string(&projection["thread"], "runtimeMode")
}

fn projection(api: &T3Api, thread: &str) -> Result<Value, String> {
    Ok(super::remote::ask(api, &super::remote::bounded(thread))?["projection"].take())
}

/// The requests as T3 Code keeps them, the oldest first.
fn waiting(api: &T3Api, thread: &str) -> Result<Vec<Value>, String> {
    Ok(open_requests(&projection(api, thread)?))
}

fn open_requests(projection: &Value) -> Vec<Value> {
    let mut all: Vec<Value> = list(projection, "runtimeRequests").iter().filter(|r| r["status"] == "pending").cloned().collect();
    all.sort_by_key(|r| time::parse(string(r, "createdAt")).unwrap_or(Time::MAX));
    all
}

/// Claude Code can ask a moment before the call stands in its transcript.
fn written(folders: &[PathBuf], session: &str, call: &str) -> Option<(String, String)> {
    (0..10).find_map(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        local_files::tool_input(folders, session, call)
    })
}

/// The oldest request without those that were `answered`, and how many others wait.
fn oldest(api: &T3Api, thread: &str, way: &Way, answered: &VecDeque<String>) -> Result<Option<(Request, usize)>, String> {
    let whole = |item: &str| {
        let which = Json::Object(vec![("threadId".into(), Json::string(thread)), ("itemId".into(), Json::string(item))]);
        serde_json::from_str::<Value>(&api.call("orchestration.getTurnItem", which).ok()?).ok()
    };
    let input = |call: &str| match way {
        Way::Here { session, folders } if !call.is_empty() => written(folders, session, call),
        _ => None,
    };
    let projection = projection(api, thread)?;
    let mut all = open_requests(&projection);
    all.retain(|r| !answered.iter().any(|id| r["id"] == **id));
    let first = all.first().map(|first| (Request::read(first, &projection, &whole, &input), all.len() - 1));
    Ok(first.or_else(|| plan(&projection).filter(|plan| !answered.contains(&plan.id)).map(|plan| (plan, 0))))
}

/// The plan that waits for a yes. Not one after which the person has written something: then Claude makes another one, or does something else.
fn plan(projection: &Value) -> Option<Request> {
    let is_last = |i: &&Value| matches!(string(i, "type"), "proposed_plan" | "user_message");
    let item = list(projection, "visibleTurnItems").iter().rev().map(|v| &v["item"]).find(is_last)?;
    let (id, text) = (string(item, "planId"), string(item, "markdown"));
    let is_over = list(projection, "plans").iter().any(|p| p["id"] == id && p["status"].as_str().is_some_and(|s| s != "active"));
    if item["type"] != "proposed_plan" || item["streaming"] == true || id.is_empty() || id.len() > MAX_ID || text.trim().is_empty() || is_over {
        return None;
    }
    // Whoever says yes has seen all of it.
    let what = if text::len(text) <= Ask::MAX_TEXT && !text.contains(CUT) { What::Plan(id.to_owned(), text.to_owned()) } else { What::Other };
    Some(Request { id: format!("plan {id}"), about: String::new(), why: String::new(), before: String::new(), what, can_auto: false })
}

fn written_before(projection: &Value) -> String {
    let turn = list(projection, "visibleTurnItems").iter().rev().map(|v| &v["item"]).take_while(|i| string(i, "type") != "user_message");
    let mut said = turn.filter(|i| string(i, "type") == "assistant_message").map(|i| hook_translator::sort_out(super::remote::words(projection, i)).said);
    let last = said.find(|said| !said.trim().is_empty()).unwrap_or_default();
    seen(&asks::around(&last, "").unwrap_or_default())
}

/// Finds a whole item of a chat by its id.
type Whole<'a> = &'a dyn Fn(&str) -> Option<Value>;
/// Finds the tool and its input by the id of the call, on this computer.
type Input<'a> = &'a dyn Fn(&str) -> Option<(String, String)>;

impl Request {
    fn read(request: &Value, projection: &Value, whole: Whole, input: Input) -> Request {
        let id = string(request, "id");
        let can_auto = matches!(mode(projection), "approval-required" | "auto-accept-edits");
        let mut read = Request { id: id.to_owned(), about: String::new(), why: String::new(), before: written_before(projection), what: What::Other, can_auto };
        let items = || list(projection, "visibleTurnItems").iter().map(|v| &v["item"]);
        let Some(item) = items().find(|i| string(i, "requestId") == id) else { return read };
        // Its Claude is gone, and nobody would hear the answer.
        if id.is_empty() || id.len() > MAX_ID || !matches!(string(&request["responseCapability"], "type"), "live" | "message") {
            return read;
        }
        let is_plain = matches!(string(item, "requestKind"), "command" | "file-read" | "file-change" | "permission");
        match string(item, "type") {
            "user_input_request" => {
                let questions: Option<Vec<Question>> = list(item, "questions").iter().map(Question::read).collect();
                if let Some(questions) = questions.filter(|all| !all.is_empty() && all.len() <= MAX_QUESTIONS) {
                    read.what = What::Questions(questions);
                }
            }
            "approval_request" if is_plain && item["pushHooks"].is_null() => {
                read.why = seen(text::head(string(item, "reason"), 1000));
                let call = string(&request["nativeRequestRef"], "nativeId");
                let is_tool = |i: &&Value| !call.is_empty() && string(&i["nativeItemRef"], "nativeId") == call && i["requestId"].is_null();
                let tool = items().find(is_tool);
                let prompt = whole_command(string(item, "prompt"), tool);
                let (about, parts) = parts(prompt, tool, input(call).filter(|_| !call.is_empty()), whole);
                let parts = parts.filter(|_| can_be_allowed_once(item));
                // What the card shows as a whole does not stand there twice.
                let start = match (parts.is_some() || prompt.is_empty(), about.is_empty()) {
                    (true, _) => about,
                    (_, true) => prompt.to_owned(),
                    _ => format!("{about}: {prompt}"),
                };
                read.about = seen(text::head(&start, 200));
                read.what = What::May(parts);
            }
            _ => {}
        }
        read
    }

    fn for_page(&self, others: usize) -> String {
        let mut page = json!({ "id": self.id, "about": self.about, "why": self.why, "before": self.before, "others": others });
        match &self.what {
            What::May(parts) => {
                page["kind"] = "may".into();
                page["parts"] = json!(parts.as_deref().unwrap_or_default());
                page["isWhole"] = parts.is_some().into();
                page["canAuto"] = (self.can_auto && parts.is_some()).into();
            }
            What::Questions(all) => {
                let option = |(_, label, about): &(String, String, String)| json!({ "label": label, "about": about });
                let options = |q: &Question| q.options.iter().map(option).collect::<Vec<_>>();
                let question = |q: &Question| json!({ "title": q.title, "words": q.words, "many": q.many, "own": q.own, "must": q.must,
                    "options": options(q) });
                page["kind"] = "questions".into();
                page["questions"] = all.iter().map(question).collect();
            }
            What::Plan(_, text) => (page["kind"], page["plan"]) = ("plan".into(), seen(text).into()),
            What::Other => page["kind"] = "other".into(),
        }
        page.to_string()
    }

    /// What T3 Code gets to hear.
    fn answer(&self, allow: Option<bool>, replies: &[Reply]) -> Result<(&'static str, Json<'static>), &'static str> {
        match (&self.what, allow) {
            // Only this once. T3 Code knows more ways to say yes, and none of them is offered here.
            (What::May(Some(_)), Some(allow)) if replies.is_empty() => Ok(("decision", Json::string(if allow { "accept" } else { "decline" }))),
            (What::Plan(..), Some(true)) if replies.is_empty() => Ok(("plan", Json::Null)),
            (What::Questions(all), None) if all.len() == replies.len() => {
                let mut answers: Vec<(Cow<str>, Json)> = Vec::new();
                for (question, reply) in all.iter().zip(replies) {
                    if let Some(answer) = question.answer(reply)? {
                        answers.push((question.id.clone().into(), answer));
                    }
                }
                if answers.is_empty() { Err(INCOMPLETE) } else { Ok(("answers", Json::Object(answers))) }
            }
            _ => Err(CHANGED),
        }
    }
}

/// T3 Code before 0.1.9 writes the tool before a command, and cuts it after so many characters. The call itself has all of it.
fn whole_command<'a>(prompt: &'a str, tool: Option<&'a Value>) -> &'a str {
    let whole = tool.filter(|t| t["type"] == "command_execution").map_or("", |t| string(t, "input"));
    let is_same = |cut: &str| cut == whole || whole.starts_with(cut) && cut.encode_utf16().count() == 400;
    if !whole.is_empty() && prompt.strip_prefix("Bash: ").is_some_and(is_same) { whole } else { prompt }
}

/// T3 Code can offer other ways to answer, or warn of one. Then they belong together, and stand there.
fn can_be_allowed_once(item: &Value) -> bool {
    let Some(options) = item["options"].as_array() else { return item["options"].is_null() };
    ["accept", "decline"].iter().all(|way| options.iter().any(|o| o["decision"] == *way && o["warning"].is_null()))
}

/// The tool, and everything that it would do. None if something of it is not known.
fn parts(prompt: &str, tool: Option<&Value>, input: Option<(String, String)>, whole: Whole) -> (String, Option<Vec<(String, String)>>) {
    let kind = tool.map_or("", |t| string(t, "type"));
    // Claude Code itself has written down here what it wants to do.
    if let Some((name, input)) = input {
        let is_same = || kind != "command_execution" || serde_json::from_str::<Value>(&input).is_ok_and(|i| i["command"] == prompt);
        let parts = Ask::parts(&input).filter(|_| is_same());
        return (name, parts);
    }
    let Some(tool) = tool else { return (String::new(), None) };
    match kind {
        "command_execution" => {
            let is_whole = !prompt.is_empty() && string(tool, "input") == prompt && !prompt.contains(CUT) && text::len(prompt) <= Ask::MAX_TEXT;
            let mut parts = vec![("command".to_owned(), seen(prompt))];
            if let Some(about) = tool["description"].as_str().filter(|d| !d.is_empty()) {
                parts.push(("description".into(), seen(text::head(about, 1000))));
            }
            ("Bash".into(), is_whole.then_some(parts))
        }
        // The list of a chat has only a short form of it. What is too long comes as a text instead.
        "dynamic_tool" => {
            let input = whole(string(tool, "id")).map(|mut answer| answer["item"]["input"].take()).filter(Value::is_object);
            (string(tool, "toolName").to_owned(), input.and_then(|input| Ask::parts(&input.to_string())))
        }
        // T3 Code tells which file, but not what changes in it.
        "file_change" => ("Edit".into(), None),
        _ => (String::new(), None),
    }
}

impl Question {
    /// None if the card could not show or answer it as it is meant.
    fn read(from: &Value) -> Option<Question> {
        let fits = |text: &str| text::len(text) <= MAX_WORDS && !text.contains(CUT);
        let options = list(from, "options").iter().map(|o| {
            let (label, about) = (string(o, "label"), string(o, "description"));
            let value = o["value"].as_str().unwrap_or(label);
            (!value.is_empty() && !label.is_empty() && fits(label) && fits(about)).then(|| (value.to_owned(), seen(label), seen(about)))
        });
        let options: Vec<_> = options.collect::<Option<_>>()?;
        let (id, words) = (string(from, "id"), string(from, "question"));
        let own = from["allowCustomAnswer"] != false;
        let has_words = !id.is_empty() && !words.is_empty() && fits(id) && fits(words);
        let is_clear = has_words && options.len() <= MAX_OPTIONS && (own || !options.is_empty());
        // Rare, and then T3 Code knows best how to ask.
        let has_rules = !from["minSelections"].is_null() || !from["maxSelections"].is_null();
        (is_clear && !has_rules).then(|| Question {
            id: id.to_owned(), title: seen(text::head(string(from, "header"), 100)), words: seen(words), options,
            many: from["multiSelect"] == true, own, must: from["required"] != false,
        })
    }

    /// As the windows of T3 Code do it: own words take the place of what is picked. None: left out.
    fn answer(&self, reply: &Reply) -> Result<Option<Json<'static>>, &'static str> {
        let own: String = reply.own.chars().filter(|c| *c == '\n' || !c.is_control() && !text::is_unseen(*c)).collect();
        let own = own.trim();
        if !own.is_empty() {
            return if self.own && text::len(own) <= MAX_OWN { Ok(Some(Json::string(own))) } else { Err(CHANGED) };
        }
        let picked: Vec<&str> = self.options.iter().enumerate().filter(|(i, _)| reply.picked.contains(i)).map(|(_, o)| o.0.as_str()).collect();
        let is_known = reply.picked.iter().all(|i| *i < self.options.len()) && (self.many || reply.picked.len() <= 1);
        match picked.first() {
            _ if !is_known => Err(CHANGED),
            None if self.must => Err(INCOMPLETE),
            None => Ok(None),
            Some(_) if self.many => Ok(Some(Json::List(picked.into_iter().map(Json::string).collect()))),
            Some(one) => Ok(Some(Json::string(one))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    fn request(id: &str, call: &str, seconds: i64) -> Value {
        json!({ "id": id, "status": "pending", "createdAt": time::format(seconds * 1000), "responseCapability": { "type": "live" },
            "nativeRequestRef": { "nativeId": call } })
    }

    fn chat(requests: Vec<Value>, items: Vec<Value>) -> Value {
        json!({ "runtimeRequests": requests, "visibleTurnItems": items.into_iter().map(|item| json!({ "item": item })).collect::<Vec<_>>() })
    }

    fn approval(kind: &str, prompt: &str) -> Value {
        json!({ "id": "i-ask", "type": "approval_request", "requestId": "r", "requestKind": kind, "prompt": prompt,
            "nativeItemRef": { "nativeId": "toolu_1" } })
    }

    fn tool(kind: &str, more: Value) -> Value {
        let mut item = json!({ "id": "i-tool", "type": kind, "nativeItemRef": { "nativeId": "toolu_1" } });
        more.as_object().unwrap().iter().for_each(|(name, value)| item[name] = value.clone());
        item
    }

    fn read(items: Vec<Value>, whole: Whole, input: Input) -> Request {
        let request = request("r", "toolu_1", 1);
        Request::read(&request, &chat(vec![request.clone()], items), whole, input)
    }

    fn part(name: &str, words: &str) -> (String, String) {
        (name.into(), words.into())
    }

    /// Whoever only needs the key does not read all chats, and gets a new one if T3 Code does not take the old one any more.
    #[cfg(unix)]
    #[test]
    fn a_key_comes_without_the_list_of_all_chats() {
        use std::os::unix::fs::PermissionsExt;
        let (temp, listener) = (crate::testing::TempDir::new(), TcpListener::bind("127.0.0.1:0").unwrap());
        let path = temp.path("");
        let home = Path::new(&path);
        for folder in ["userdata", "bin"] {
            std::fs::create_dir(home.join(folder)).unwrap();
        }
        std::fs::write(home.join("userdata/environment-id"), "e").unwrap();
        std::fs::write(home.join("userdata/server-runtime.json"), json!({ "port": listener.local_addr().unwrap().port() }).to_string()).unwrap();
        let program = home.join("bin/t3");
        std::fs::write(&program, "#!/bin/sh\necho x >> \"$T3CODE_HOME/keys\"\necho abcdefghijklmnopqrstuvwxyz\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let says: Arc<Mutex<(Vec<String>, bool)>> = Arc::default();
        let mine = says.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                let mut says = lock(&mine);
                says.0.push(String::from_utf8_lossy(&head).split(' ').nth(1).unwrap().to_owned());
                // It refuses a key only once.
                let is_good = !(head.windows(7).any(|part| part == b"Bearer ") && std::mem::take(&mut says.1));
                let about = json!({ "environmentId": "e", "orchestrationProtocolVersion": 2, "authenticated": is_good, "auth": { "bootstrapMethods": ["desktop-bootstrap"] } });
                let _ = write!(stream, "HTTP/1.0 200 OK\r\n\r\n{about}");
            }
        });
        let keys = || std::fs::read_to_string(home.join("keys")).unwrap().lines().count();
        let asked = Asked::default();
        assert!(asked.key_at(home).is_ok() && keys() == 1);
        let before = lock(&says).0.len();
        assert!(asked.key_at(home).is_ok() && keys() == 1, "the same key");
        assert_eq!(["/api/auth/session"], lock(&says).0[before..]);
        assert!(asked.key.try_lock().is_ok(), "the cards can have it meanwhile");
        lock(&says).1 = true;
        assert!(asked.key_at(home).is_ok() && keys() == 2, "T3 Code has started again");
        assert!(lock(&says).0.iter().all(|path| !path.contains("orchestration")));
    }

    #[test]
    fn nobody_can_allow_what_is_not_shown_as_a_whole() {
        let may = |ask: Value, tool: Value, whole: Whole, input: Input| match read(vec![tool, ask], whole, input).what {
            What::May(parts) => parts,
            other => panic!("{other:?}"),
        };
        let (none, not_here): (Whole, Input) = (&|_| None, &|_| None);
        let run = |input: &str| tool("command_execution", json!({ "input": input, "description": "Push it" }));
        let push = "git push --force\nrm -rf \u{202e}x";
        assert_eq!(Some(vec![part("command", "git push --force\nrm -rf [U+202E]x"), part("description", "Push it")]),
            may(approval("command", push), run(push), none, not_here));
        assert_eq!(None, may(approval("command", "git push"), run(push), none, not_here), "the question shows less than the tool does");
        let long = "x".repeat(Ask::MAX_TEXT + 1);
        assert_eq!(None, may(approval("command", &long), run(&long), none, not_here));
        assert_eq!(None, may(approval("command", "It wants to push"), json!({ "id": "other" }), none, not_here), "only a title of T3 Code");
        // T3 Code tells which file, and not what changes in it. The files of this computer do.
        let edit = || tool("file_change", json!({ "fileName": "/a/b.rs" }));
        assert_eq!(None, may(approval("file-change", "b.rs"), edit(), none, not_here));
        assert_eq!("Edit: b.rs", read(vec![edit(), approval("file-change", "b.rs")], none, not_here).about);
        let written = |call: &str| (call == "toolu_1").then(|| ("Edit".to_owned(), r#"{"file_path":"/a/b.rs","new_string":"<b>"}"#.to_owned()));
        assert_eq!(Some(vec![part("file_path", "/a/b.rs"), part("new_string", "<b>")]), may(approval("file-change", "b.rs"), edit(), none, &written));
        let other = |_: &str| Some(("Bash".to_owned(), r#"{"command":"ls"}"#.to_owned()));
        assert_eq!(None, may(approval("command", "rm x"), run("rm x"), none, &other), "not the same call");
        // The tool of a server: only its whole item has all of its input, and not if that was cut as well.
        let server = || tool("dynamic_tool", json!({ "toolName": "mcp__mail__send", "input": { "to": "a..." } }));
        let mail = |id: &str| (id == "i-tool").then(|| json!({ "item": { "input": { "to": "all@example.com", "count": 3 } } }));
        assert_eq!(Some(vec![part("count", "3"), part("to", "all@example.com")]),
            may(approval("command", "Send"), server(), &mail, not_here).map(|mut all| { all.sort(); all }));
        assert_eq!(None, may(approval("command", "Send"), server(), &|_| Some(json!({ "item": { "input": "{\"to\":\"a" } })), not_here));
        // T3 Code warns, or offers no plain yes and no.
        for options in [json!([]), json!([{ "decision": "accept", "warning": "This is for all" }, { "decision": "decline" }]),
            json!([{ "decision": "acceptAlways" }, { "decision": "decline" }])] {
            let mut ask = approval("command", "ls");
            ask["options"] = options;
            assert_eq!(None, may(ask, run("ls"), none, not_here));
        }
    }

    #[test]
    fn only_yes_for_once_or_no_goes_back() {
        let shown = read(vec![tool("command_execution", json!({ "input": "ls" })), approval("command", "ls")], &|_| None, &|_| None);
        let said = |allow| shown.answer(allow, &[]).map(|(name, answer)| format!("{name} {}", answer.compact()));
        assert_eq!((Ok(r#"decision "accept""#.to_owned()), Ok(r#"decision "decline""#.to_owned())), (said(Some(true)), said(Some(false))));
        assert_eq!(Err(CHANGED), said(None));
        assert_eq!(Err(CHANGED), shown.answer(Some(true), &[Reply::default()]).map(|_| ()));
        let hidden = read(vec![approval("command", "ls")], &|_| None, &|_| None);
        assert_eq!([Err(CHANGED), Err(CHANGED)], [true, false].map(|allow| hidden.answer(Some(allow), &[]).map(|_| ())));
    }

    #[test]
    fn what_only_t3_code_can_ask_stays_there() {
        let is_other = |change: &dyn Fn(&mut Value, &mut Value)| {
            let (mut request, mut item) = (request("r", "toolu_1", 1), approval("command", "ls"));
            change(&mut request, &mut item);
            let chat = chat(vec![request.clone()], vec![tool("command_execution", json!({ "input": "ls" })), item]);
            Request::read(&request, &chat, &|_| None, &|_| None).what == What::Other
        };
        assert!(!is_other(&|_, _| {}));
        assert!(is_other(&|r, _| r["responseCapability"]["type"] = "not_resumable".into()));
        assert!(is_other(&|_, i| i["requestKind"] = "mcp-elicitation".into()));
        assert!(is_other(&|_, i| i["pushHooks"] = json!({ "files": ["pre-push"] })));
        assert!(is_other(&|_, i| i["type"] = "auth_refresh_request".into()));
        assert!(is_other(&|_, i| i["requestId"] = "another".into()));
        assert!(is_other(&|_, i| (i["type"], i["questions"]) = ("user_input_request".into(), json!([]))));
    }

    fn questions(all: Value) -> Request {
        read(vec![json!({ "id": "q", "type": "user_input_request", "requestId": "r", "questions": all })], &|_| None, &|_| None)
    }

    #[test]
    fn answers_are_what_the_windows_of_t3_code_send() {
        let two = questions(json!([
            { "id": "Which one?", "header": "Colour", "question": "Which one?",
                "options": [{ "label": "Red", "description": "Loud" }, { "label": "Blue", "value": "b" }] },
            { "id": "q2", "question": "Which pages?", "multiSelect": true,
                "options": [{ "label": "Shop" }, { "label": "Cart" }, { "label": "Help" }] },
        ]));
        let reply = |picked: &[usize], own: &str| Reply { picked: picked.into(), own: own.into() };
        let said = |replies: &[Reply]| two.answer(None, replies).map(|(name, answer)| format!("{name} {}", answer.compact()));
        assert_eq!(Ok(r#"answers {"Which one?":"b","q2":["Shop","Help"]}"#.into()), said(&[reply(&[1], ""), reply(&[2, 0], "")]));
        assert_eq!(Ok(r#"answers {"Which one?":"None, \"4\"","q2":"All"}"#.into()),
            said(&[reply(&[1], " None,\u{200b} \"4\"\u{7}\n"), reply(&[], "All")]), "own words come first");
        assert_eq!(Err(INCOMPLETE), said(&[reply(&[1], " "), reply(&[], "")]));
        let long = "x".repeat(MAX_OWN + 1);
        for wrong in [vec![reply(&[1], "")], vec![reply(&[2], ""), reply(&[0], "")], vec![reply(&[0, 1], ""), reply(&[0], "")],
            vec![reply(&[], &long), reply(&[0], "")]] {
            assert_eq!(Err(CHANGED), said(&wrong));
        }
        assert_eq!(Err(CHANGED), two.answer(Some(true), &[]).map(|_| ()), "a question cannot be allowed");
        let free = questions(json!([{ "id": "a", "question": "A?", "required": false }, { "id": "b", "question": "B?" }]));
        assert_eq!(Ok(r#"{"b":"yes"}"#.into()), free.answer(None, &[Reply::default(), reply(&[], "yes")]).map(|(_, answer)| answer.compact()));
        let strict = questions(json!([{ "id": "a", "question": "A?", "allowCustomAnswer": false, "options": [{ "label": "x" }] }]));
        assert_eq!(Err(CHANGED), strict.answer(None, &[reply(&[], "mine")]).map(|_| ()));
        for odd in [json!([{ "id": "a", "question": "A?", "allowCustomAnswer": false }]),
            json!([{ "id": "a", "question": "x".repeat(MAX_WORDS + 1) }]), json!([{ "question": "A?" }]),
            json!([{ "id": "a", "question": "A?", "options": [{ "label": 5 }] }]), json!([{ "id": "a", "question": "A?", "minSelections": 2 }])] {
            assert_eq!(What::Other, questions(odd).what);
        }
    }

    #[test]
    fn a_command_of_an_older_t3_code_is_whole_too() {
        let long = format!("echo {}", "x".repeat(500));
        let show = |prompt: &str, input: &str| read(vec![tool("command_execution", json!({ "input": input })), approval("command", prompt)], &|_| None, &|_| None);
        for (prompt, input) in [("Bash: rm -rf build".to_owned(), "rm -rf build"), (format!("Bash: {}", &long[..400]), &long)] {
            let shown = show(&prompt, input);
            assert_eq!(("Bash", What::May(Some(vec![part("command", input)]))), (&*shown.about, shown.what));
        }
        // It must be the same command, and cut only where T3 Code cuts.
        for (prompt, input) in [("Bash: rm -rf build", "rm -rf /"), ("Bash: rm", "rm -rf /"), ("Bash: ", "rm -rf /"), ("Bash: rm -rf build", "")] {
            assert_eq!(What::May(None), show(prompt, input).what, "{prompt}");
        }
    }

    /// A T3 Code with one chat. `how`: what it does with each new command. It remembers commands as the real one does.
    fn t3(chats: Vec<Value>, how: &'static [&str]) -> (Way, Arc<Mutex<Vec<Value>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let way = Way::There(T3Api::at(listener.local_addr().unwrap(), "key"));
        let took: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (mine, mut chats, mut how) = (took.clone(), chats.into_iter(), how.iter());
        std::thread::spawn(move || {
            let mut now = Value::Null;
            for mut stream in listener.incoming().flatten() {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                if !head.starts_with(b"GET /ws") {
                    now = chats.next().unwrap_or(now);
                    let _ = write!(stream, "HTTP/1.0 200 OK\r\n\r\n{}", json!({ "projection": now }));
                    continue;
                }
                write!(stream, "HTTP/1.1 101 Switching Protocols\r\n\r\n").unwrap();
                let mut start = [0; 8];
                stream.read_exact(&mut start).unwrap();
                let mut content = vec![0; usize::from(u16::from_be_bytes([start[2], start[3]]))];
                stream.read_exact(&mut content).unwrap();
                let command = serde_json::from_slice::<Value>(&content).unwrap()["payload"].take();
                let is_known = lock(&mine).iter().any(|c| c["commandId"] == command["commandId"]);
                let what = if is_known { "take" } else { how.next().unwrap() };
                if !is_known && what != "refuse" {
                    lock(&mine).push(command);
                }
                let exit = match what {
                    "break" => continue, // It has the answer, and ends before it says so.
                    "refuse" => json!({ "_tag": "Failure", "cause": [{ "_tag": "Fail",
                        "error": { "message": format!("Runtime request {} is resolved.", "x".repeat(300)) } }] }),
                    _ => json!({ "_tag": "Success" }),
                };
                let answer = json!({ "_tag": "Exit", "requestId": "1", "exit": exit }).to_string();
                stream.write_all(&[0x81, 126]).unwrap();
                stream.write_all(&(answer.len() as u16).to_be_bytes()).unwrap();
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        (way, took)
    }

    /// Two requests, and what is left of them.
    fn waits(ids: &[&str]) -> Value {
        let mut items = vec![tool("command_execution", json!({ "input": "ls" }))];
        items.extend(ids.iter().map(|id| {
            let mut ask = approval("command", "ls");
            (ask["requestId"], ask["id"]) = ((*id).into(), format!("i-{id}").into());
            ask
        }));
        // The newest stands first.
        chat(ids.iter().enumerate().rev().map(|(i, id)| request(id, "toolu_1", i as i64)).collect(), items)
    }

    #[test]
    fn an_answer_counts_once_and_only_for_what_was_shown() {
        let (way, took) = t3(vec![waits(&["a", "b"]), waits(&["a", "b"]), waits(&["b"])], &["break", "take"]);
        let asked = Asked::default();
        let answer = |id: &str, allow: bool| asked.answer("k", "t", &way, id, (Some(allow), &[]), &|_| {}).map(|done| (done.others, done.words));
        assert_eq!(Err(CHANGED), answer("a", true), "nobody has seen it");
        let shown = |asked: &Asked| asked.show("k", "t", &way).unwrap().map(|text| serde_json::from_str::<Value>(&text).unwrap());
        let first = shown(&asked).unwrap();
        assert_eq!((json!("a"), json!(1), json!(true)), (first["id"].clone(), first["others"].clone(), first["isWhole"].clone()), "the oldest one");
        assert_eq!(Err(CHANGED), answer("b", true), "it only waits behind the other one");
        assert_eq!(Err(CHANGED), asked.answer("other", "t", &way, "a", (Some(true), &[]), &|_| {}).map(|_| ()));
        assert_eq!(Err(UNSURE), answer("a", true));
        assert_eq!(Ok((true, None)), answer("a", true), "sent once more, and it had arrived");
        assert_eq!(Err(CHANGED), answer("a", true));
        // T3 Code can still name it for a moment.
        assert_eq!(json!("b"), shown(&asked).unwrap()["id"]);
        assert_eq!(Ok((false, None)), answer("b", false));
        let took = lock(&took);
        assert_eq!(2, took.len());
        assert_eq!(json!({ "type": "runtime-request.respond", "threadId": "t", "requestId": "a", "commandId": took[0]["commandId"],
            "decision": "accept" }), took[0]);
        assert_eq!((json!("b"), json!("decline")), (took[1]["requestId"].clone(), took[1]["decision"].clone()));
    }

    #[test]
    fn auto_stops_claude_switches_and_lets_it_go_on() {
        let of = |mut chat: Value, mode: &str, run: &str| {
            chat["thread"] = json!({ "runtimeMode": mode });
            chat["runs"] = json!([{ "id": "r", "status": run }]);
            chat
        };
        let asks = |mode: &str| of(waits(&["a"]), mode, "waiting");
        let kinds = |took: &Mutex<Vec<Value>>| lock(took).iter().map(|t| string(t, "type").to_owned()).collect::<Vec<_>>();
        let auto = |asked: &Asked, way: &Way| asked.auto("k", "t", way, "a", &|_| {}).map(|done| done.words);
        let show = |asked: &Asked, way: &Way| serde_json::from_str::<Value>(&asked.show("k", "t", way).unwrap().unwrap()).unwrap();
        // T3 Code still counts the turn as running at first, and then does not answer to the last one.
        let after = of(waits(&[]), "auto", "interrupted");
        let (way, took) = t3(vec![asks("approval-required"), asks("approval-required"), after], &["take", "refuse", "take", "break"]);
        let asked = Asked::default();
        assert_eq!(Err(CHANGED), auto(&asked, &way), "nobody has seen it");
        assert_eq!(json!(true), show(&asked, &way)["canAuto"]);
        assert_eq!([Err(UNSURE), Ok(None), Err(CHANGED)], [auto(&asked, &way), auto(&asked, &way), auto(&asked, &way)]);
        assert_eq!(vec!["run.interrupt", "thread.runtime-mode.set", "message.dispatch"], kinds(&took), "stopped only once");
        let all = lock(&took).clone();
        assert_eq!((json!("r"), json!("auto"), json!(GO_ON)), (all[0]["runId"].clone(), all[1]["runtimeMode"].clone(), all[2]["text"].clone()));
        // It never switches: Claude goes on all the same.
        let mut never = vec!["take"];
        never.extend(["refuse"; 20]);
        never.push("take");
        let (way, took) = t3(vec![asks("auto-accept-edits"), asks("auto-accept-edits")], never.leak());
        let asked = Asked::default();
        show(&asked, &way);
        assert_eq!((Ok(Some(NO_AUTO)), vec!["run.interrupt".to_owned(), "message.dispatch".into()]), (auto(&asked, &way), kinds(&took)));
        // Answered in T3 Code meanwhile: nothing is stopped.
        let (way, took) = t3(vec![asks("approval-required"), of(waits(&[]), "approval-required", "running")], &[]);
        let asked = Asked::default();
        show(&asked, &way);
        assert_eq!((Ok(Some(OVER)), 0), (auto(&asked, &way), lock(&took).len()));
        // It is in Auto already.
        let (way, _) = t3(vec![asks("auto")], &[]);
        assert_eq!(json!(false), show(&Asked::default(), &way)["canAuto"]);
    }

    #[test]
    fn a_plan_is_built_once_after_a_yes() {
        let item = |kind: &str, id: &str| json!({ "id": id, "type": kind, "planId": id, "markdown": "# Plan\n1. Do it", "text": "Go on" });
        let ready = || chat(vec![], vec![item("user_message", "u"), item("proposed_plan", "p")]);
        let (way, took) = t3(vec![ready()], &["take", "break", "take"]);
        let asked = Asked::default();
        let answer = |allow| asked.answer("k", "t", &way, "plan p", (allow, &[]), &|_| {}).map(|done| done.words);
        assert_eq!(Err(CHANGED), answer(Some(true)), "nobody has seen it");
        let shown: Value = serde_json::from_str(&asked.show("k", "t", &way).unwrap().unwrap()).unwrap();
        assert_eq!((json!("plan"), json!("# Plan\n1. Do it")), (shown["kind"].clone(), shown["plan"].clone()));
        assert_eq!(Err(CHANGED), answer(Some(false)), "a no is a message");
        assert_eq!([Err(UNSURE), Ok(None), Err(CHANGED)], [answer(Some(true)), answer(Some(true)), answer(Some(true))]);
        let took = lock(&took);
        assert_eq!((2, json!("default")), (took.len(), took[0]["interactionMode"].clone()));
        assert_eq!((json!("PLEASE IMPLEMENT THIS PLAN:\n# Plan\n1. Do it"), json!({ "threadId": "t", "planId": "p" })), (took[1]["text"].clone(), took[1]["sourcePlanRef"].clone()));
        // Not one that is written, is over, or that the person has written about.
        let mut others = [ready(), ready(), ready(), chat(vec![], vec![item("proposed_plan", "p"), item("user_message", "u")])];
        others[0]["visibleTurnItems"][1]["item"]["streaming"] = true.into();
        others[1]["plans"] = json!([{ "id": "p", "status": "superseded" }]);
        others[2]["visibleTurnItems"][1]["item"]["markdown"] = " ".into();
        assert!(others.iter().all(|chat| plan(chat).is_none()));
        let mut long = ready();
        long["visibleTurnItems"][1]["item"]["markdown"] = "x".repeat(Ask::MAX_TEXT + 1).into();
        assert_eq!(Some(What::Other), plan(&long).map(|plan| plan.what));
    }

    #[test]
    fn what_was_answered_somewhere_else_is_over() {
        for (left, wanted) in [(vec![], Ok(Some(OVER))), (vec!["a"], Err(NOT_TAKEN))] {
            let (way, took) = t3(vec![waits(&["a"]), waits(&left)], &["refuse"]);
            let (asked, logged) = (Asked::default(), Mutex::new(String::new()));
            asked.show("k", "t", &way).unwrap().unwrap();
            assert_eq!(wanted, asked.answer("k", "t", &way, "a", (Some(true), &[]), &|words| lock(&logged).push_str(words)).map(|done| done.words));
            assert!(lock(&took).is_empty() && !lock(&logged).contains("xxx"));
        }
    }

    #[test]
    fn waits_for_a_call_that_is_written_a_moment_later() {
        let folder = std::env::temp_dir().join(format!("classroom-written-{}", std::process::id()));
        let project = folder.join("projects/p");
        std::fs::create_dir_all(&project).unwrap();
        let file = project.join("s-1.jsonl");
        std::fs::write(&file, "{}\n").unwrap();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let call = r#"{"type":"tool_use","id":"toolu_1","name":"Edit","input":{"file_path":"a"}}"#;
            std::fs::write(&file, format!(r#"{{"type":"assistant","message":{{"content":[{call}]}}}}"#)).unwrap();
        });
        assert_eq!(Some(("Edit".into(), r#"{"file_path":"a"}"#.into())), written(std::slice::from_ref(&folder), "s-1", "toolu_1"));
        late.join().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn it_remembers_only_so_much() {
        let (way, _) = t3(vec![waits(&["a"])], &[]);
        let asked = Asked::default();
        for i in 0..KEEP + 9 {
            asked.show(&i.to_string(), "t", &way).unwrap().unwrap();
            asked.show(&i.to_string(), "t", &way).unwrap().unwrap();
        }
        assert_eq!(KEEP, lock(&asked.memory).shown.len());
    }
}
