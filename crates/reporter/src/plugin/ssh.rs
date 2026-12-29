//! Connecting another computer by its name alone. T3 Code there wants a pairing code. So this logs in there with the person's own ssh, as T3 Code itself
//! does it, and lets the T3 Code that runs there make one. Nothing is installed or changed there except that code.
//! What the person types never becomes an option or a command (`Target::parse`), and a password goes only to ssh and is never saved.

use crate::restart;
use classroom_core::text;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Holds the password for ssh, which asks us for it (`answer_ssh`).
const SECRET: &str = "CLASSROOM_SSH_SECRET";
const PATIENCE: Duration = Duration::from_secs(45);

/// The page shows the lines for the login after a message that begins like this.
pub const LOGIN: &str = "Log in to that computer: type the user name that you have there, and its password. The password is not saved.";
pub const WRONG_LOGIN: &str = "Log in to that computer: it did not take this user name or password.";
pub const NO_SSH: &str = "Windows has no SSH here. Add \"OpenSSH Client\" under Optional features in the settings of Windows, or paste a link from T3 Code.";
pub const NOBODY: &str = "No computer answers to this name or address. Is it on, and in the same network?";
pub const NO_LOGIN: &str = "That computer does not take SSH. In T3 Code, open Settings, \"Sharing & access\", click \"Create link\" for it, and paste the link here.";
pub const OTHER_KEY: &str = "Another computer seems to answer to this name than before: its SSH key has changed. If you know why, connect to it once in a terminal with ssh.";
pub const NO_T3: &str = "You can log in there, but this user has no T3 Code there. Connect to that computer in T3 Code first, or type the other user before the name: user@name";
pub const CLOSED: &str = "T3 Code does not run on that computer right now. Connect to it in T3 Code first, then try again.";
pub const NO_CODE: &str = "T3 Code on that computer did not make a code. In T3 Code, open Settings, \"Sharing & access\", click \"Create link\" for it, and paste the link here.";

/// Runs there. It only uses the very program that runs: another version could change T3 Code's database. What a login prints by itself comes before our words.
const SCRIPT: &str = r#"h="${T3CODE_HOME:-$HOME/.t3}"; r="$h/userdata/server-runtime.json"
[ -f "$r" ] || { if [ -d "$h/userdata" ]; then echo classroom-closed; else echo classroom-none; fi; exit 0; }
n() { tr -d ' \n\r' <"$r" | sed -n "s/.*\"$1\":\([0-9][0-9]*\).*/\1/p"; }
pid=$(n pid); port=$(n port)
[ -n "$pid" ] && kill -0 "$pid" 2>/dev/null || { echo classroom-closed; exit 0; }
exe=$(readlink "/proc/$pid/exe" 2>/dev/null || ps -o comm= -p "$pid"); exe="${exe% (deleted)}"
second=$(tr '\0' '\n' <"/proc/$pid/cmdline" 2>/dev/null | sed -n 2p)
cd "/proc/$pid/cwd" 2>/dev/null || cd "$HOME"
code() { "$@" auth pairing create --base-dir "$h" --ttl 5m --label "Claude Classroom" --json </dev/null; }
case "$second" in
  *.mjs|*.cjs|*.js) out=$(ELECTRON_RUN_AS_NODE=1; export ELECTRON_RUN_AS_NODE; code "$exe" "$second") ;;
  *) out=$(code "$exe") ;;
esac
printf '\nclassroom-port %s\nclassroom-environment %s\nclassroom-code %s\n' "$port" "$(cat "$h/userdata/environment-id")" "$(printf %s "$out" | tr -d '\n\r')"
"#;

/// Whoever the person wants to reach, as ssh understands it. The name can also be one of their own in ssh's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub user: String,
    pub host: String,
    pub port: Option<u16>,
}

impl Target {
    /// "my-server", "192.168.1.7", "me@my-server:2222", "ssh me@my-server", or the address of a page there.
    pub fn parse(typed: &str) -> Option<Target> {
        let typed = typed.trim();
        let typed = typed.strip_prefix("ssh ").unwrap_or(typed).trim();
        let place = typed.split_once("://").map_or(typed, |(_, rest)| rest).split(['/', '?', '#']).next()?;
        let (user, place) = place.rsplit_once('@').unwrap_or(("", place));
        let (host, port) = match place.rsplit_once(':') {
            _ if place.parse::<std::net::Ipv6Addr>().is_ok() => (place, None),
            Some((host, port)) if !port.contains(']') => (host, Some(port.parse().ok().filter(|p| *p != 0)?)),
            _ => (place, None),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let target = Target { user: user.into(), host: host.into(), port };
        (!host.is_empty() && target.is_harmless()).then_some(target)
    }

    /// Nothing in it can be an option of ssh, or mean something to a shell or in ssh's settings.
    fn is_harmless(&self) -> bool {
        let is_good = |text: &str, more: &str| text.len() <= 253 && !text.starts_with('-') && text.chars().all(|c| c.is_alphanumeric() || more.contains(c));
        is_good(&self.host, ".-_:") && is_good(&self.user, ".-_\\")
    }

    /// With the user name that the person typed into its own line.
    pub fn with_user(mut self, user: &str) -> Option<Target> {
        if !user.trim().is_empty() {
            self.user = user.trim().into();
        }
        self.is_harmless().then_some(self)
    }

    /// As it can be parsed again.
    pub fn text(&self) -> String {
        let user = if self.user.is_empty() { String::new() } else { format!("{}@", self.user) };
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        user + &host + &self.port.map_or_else(String::new, |port| format!(":{port}"))
    }

    /// Where a running ssh leads that holds a port open and does nothing else, as T3 Code starts it. `words`: its command line.
    pub fn of_tunnel(words: &[String]) -> Option<Target> {
        let has = |option: &str| words.iter().any(|word| word == option);
        let port = words.iter().position(|word| word == "-p").and_then(|at| words.get(at + 1)?.parse().ok());
        // With a word of its own for the port, a colon can only belong to an address.
        let last = words.last().filter(|_| has("-N") && has("-L"))?;
        let (user, host) = last.rsplit_once('@').unwrap_or(("", last));
        let target = Target { user: user.into(), host: host.into(), port };
        (!host.is_empty() && target.is_harmless()).then_some(target)
    }
}

/// What ssh's own settings say about a name.
#[derive(Debug, PartialEq)]
pub struct Known {
    pub host: String,
    /// The person's settings say nothing about computers that ssh meets for the first time.
    asks: bool,
}

#[derive(Debug, PartialEq)]
pub struct Paired {
    pub code: String,
    pub environment: String,
    pub port: u16,
}

pub struct Ssh {
    pub program: Option<PathBuf>,
}

impl Ssh {
    pub fn find() -> Ssh {
        let mut folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
        folders.extend(std::env::var_os("SystemRoot").map(|system| Path::new(&system).join("System32").join("OpenSSH")));
        Ssh { program: restart::find_in("ssh", &folders) }
    }

    /// Only reads settings, and connects to nobody.
    pub fn look_up(&self, target: &Target) -> Result<Known, &'static str> {
        let done = self.run(&["-G"], target, "", "").map_err(|_| NO_SSH)?;
        let value = |name: &str| done.out.lines().find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(' ').map(str::trim));
        let asks = value("stricthostkeychecking").is_none_or(|v| v == "ask");
        Ok(Known { host: value("hostname").filter(|h| !h.is_empty()).unwrap_or(&target.host).into(), asks })
    }

    /// `address`: where the name leads, if ssh itself cannot find that out. The second part of an error is for the log.
    pub fn pair(&self, target: &Target, known: &Known, address: Option<String>, password: &str) -> Result<Paired, (&'static str, String)> {
        let mut options = vec!["-T", "-o", "ConnectTimeout=8", "-o", "NumberOfPasswordPrompts=1", "-o", "ClearAllForwardings=yes", "-o", "ForwardAgent=no",
            "-o", "ControlMaster=no", "-o", "ControlPath=none", "-o", "RemoteCommand=none", "-o", "PermitLocalCommand=no"];
        options.extend(["-o", if password.is_empty() { "BatchMode=yes" } else { "BatchMode=no" }]);
        if known.asks {
            // As everybody answers it. A computer whose key has changed is still refused.
            options.extend(["-o", "StrictHostKeyChecking=accept-new"]);
        }
        let done = self.run(&options, target, SCRIPT, password).map_err(|why| (NO_SSH, why))?;
        let why = problem(&done.err, !password.is_empty());
        if let (true, Some(address)) = (done.err.contains("resolve hostname"), address) {
            // Its key stays with its name.
            let (host, name) = (format!("HostName={address}"), format!("HostKeyAlias={}", known.host));
            options.extend(["-o", &host, "-o", &name]);
            let done = self.run(&options, target, SCRIPT, password).map_err(|why| (NO_SSH, why))?;
            return read(&done.out).map_err(|e| (e.unwrap_or(problem(&done.err, !password.is_empty())), last_line(&done.err)));
        }
        read(&done.out).map_err(|e| (e.unwrap_or(why), last_line(&done.err)))
    }

    fn run(&self, options: &[&str], target: &Target, input: &str, password: &str) -> Result<Done, String> {
        let program = self.program.as_ref().ok_or("ssh was not found")?;
        let mut command: Command = restart::quiet(program);
        command.args(options);
        if let Some(port) = target.port {
            command.args(["-p", &port.to_string()]);
        }
        if !target.user.is_empty() {
            command.args(["-l", &target.user]);
        }
        command.args(["--", &target.host]);
        if !input.is_empty() {
            command.arg("sh");
        }
        if !password.is_empty() {
            let me = std::env::current_exe().map_err(|e| e.to_string())?;
            // Older ones only ask a program if there is a screen.
            command.env(SECRET, password).env("SSH_ASKPASS", me).env("SSH_ASKPASS_REQUIRE", "force").env("DISPLAY", std::env::var_os("DISPLAY").unwrap_or_else(|| "classroom".into()));
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("ssh could not be started: {e}"))?;
        if let Some(mut to) = child.stdin.take() {
            let _ = to.write_all(input.as_bytes()); // Whoever could not log in does not read it.
        }
        let (out, err) = (gather(child.stdout.take()), gather(child.stderr.take()));
        let start = Instant::now();
        while matches!(child.try_wait(), Ok(None)) {
            if start.elapsed() > PATIENCE {
                restart::end_all(&mut child);
                return Ok(Done { out: String::new(), err: "Connection timed out".into() });
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        // Something that a login has left running there can hold the line open.
        let hear = |from: std::sync::mpsc::Receiver<String>| from.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
        Ok(Done { out: hear(out), err: hear(err) })
    }
}

struct Done {
    out: String,
    err: String,
}

fn gather(from: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<String> {
    let (send, receive) = std::sync::mpsc::channel();
    let work = move || {
        let mut bytes = Vec::new();
        if let Some(from) = from {
            let _ = from.take(256 << 10).read_to_end(&mut bytes);
        }
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    };
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(work);
    receive
}

/// What our script said. An error without words: it did not even begin.
fn read(out: &str) -> Result<Paired, Option<&'static str>> {
    let after = |name: &str| out.lines().find_map(|line| line.trim().strip_prefix(name)).map(str::trim);
    if after("classroom-none").is_some() {
        return Err(Some(NO_T3));
    }
    if after("classroom-closed").is_some() {
        return Err(Some(CLOSED));
    }
    let told = after("classroom-code").ok_or(None)?;
    let json = told.find('{').and_then(|start| told.get(start..)).unwrap_or_default();
    let code = serde_json::Deserializer::from_str(json).into_iter::<Value>().next().and_then(Result::ok).and_then(|v| v["credential"].as_str().map(str::to_owned));
    let is_word = |word: &str| (4..=400).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b));
    let (Some(code), Some(environment), Some(port)) = (code, after("classroom-environment"), after("classroom-port").and_then(|p| p.parse().ok())) else { return Err(Some(NO_CODE)) };
    if is_word(&code) && is_word(environment) { Ok(Paired { code, environment: environment.into(), port }) } else { Err(Some(NO_CODE)) }
}

/// In words for the person. ssh always speaks English.
fn problem(said: &str, had_password: bool) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
    if has(&["IDENTIFICATION HAS CHANGED", "Host key verification failed"]) {
        OTHER_KEY
    } else if has(&["Permission denied", "authentication failures"]) {
        if had_password { WRONG_LOGIN } else { LOGIN }
    } else if has(&["Connection refused", "Connection reset", "Connection closed", "kex_exchange"]) {
        NO_LOGIN
    } else if has(&["resolve hostname", "timed out", "No route", "unreachable"]) {
        NOBODY
    } else {
        NO_CODE
    }
}

fn last_line(said: &str) -> String {
    text::clean(said.lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default(), 200)
}

/// ssh has started this program to hear the password. Returns whether that was so.
pub fn answer_ssh() -> bool {
    let Some(secret) = std::env::var_os(SECRET) else { return false };
    let _ = writeln!(std::io::stdout(), "{}", secret.to_string_lossy());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_enough_and_never_an_option() {
        let target = |typed: &str| Target::parse(typed).map(|t| (t.user, t.host, t.port));
        let is = |user: &str, host: &str, port| Some((user.to_owned(), host.to_owned(), port));
        assert_eq!(is("", "my-server", None), target("  my-server "));
        assert_eq!(is("", "192.168.1.7", None), target("192.168.1.7"));
        assert_eq!(is("me", "my-server.local", Some(2222)), target("me@my-server.local:2222"));
        assert_eq!(is("me", "gpu", None), target("ssh me@gpu"));
        assert_eq!(is("", "10.0.0.5", Some(3773)), target("http://10.0.0.5:3773/"));
        assert_eq!(is("", "fd12::1", None), target("fd12::1"));
        assert_eq!(is("", "fd12::1", Some(22)), target("[fd12::1]:22"));
        assert_eq!(is("WORK\\me", "pc", None), target("WORK\\me@pc"));
        for bad in ["", "-oProxyCommand=x", "a@-oProxyCommand=x", "-l@pc", "ssh -p 22 pc", "pc;reboot", "$(x)", "pc:0", "pc:99999", "a b", "me@", "`x`", "pc%h"] {
            assert_eq!(None, target(bad), "{bad}");
        }
        for text in ["me@pc:22", "pc", "[fd12::1]:22"] {
            assert_eq!(text, Target::parse(text).unwrap().text());
        }
        assert_eq!(None, Target::parse("pc").unwrap().with_user("-x"));
        assert_eq!("me@pc", Target::parse("you@pc").unwrap().with_user(" me ").unwrap().text());
    }

    #[test]
    fn knows_where_the_tunnels_of_t3_code_lead() {
        let tunnel = |line: &str| Target::of_tunnel(&line.split(' ').map(str::to_owned).collect::<Vec<_>>()).map(|t| t.text());
        assert_eq!(Some("me@gpu:2222".into()), tunnel("ssh.exe -o BatchMode=no -p 2222 -o ExitOnForwardFailure=yes -n -N -L 5000:127.0.0.1:3773 me@gpu"));
        assert_eq!(Some("gpu".into()), tunnel("ssh -n -N -L 5000:127.0.0.1:3773 -- gpu"));
        assert_eq!(None, tunnel("ssh -L 5000:127.0.0.1:3773 gpu"), "somebody works in it");
        assert_eq!(None, tunnel("ssh gpu"));
        assert_eq!(None, tunnel(""));
    }

    #[test]
    fn understands_what_is_said_there() {
        let said = "Welcome!\n\nclassroom-port 3773\nclassroom-environment env-1\nclassroom-code {  \"id\": \"x\",  \"credential\": \"ABCD2345\"} more\n";
        assert_eq!(Ok(Paired { code: "ABCD2345".into(), environment: "env-1".into(), port: 3773 }), read(said));
        assert_eq!(Err(Some(NO_CODE)), read(&said.replace("ABCD2345", "AB CD&x")));
        assert_eq!(Err(Some(NO_CODE)), read(&said.replace("env-1", "")));
        assert_eq!(Err(Some(NO_CODE)), read("classroom-port 1\nclassroom-environment e\nclassroom-code \n"));
        assert_eq!((Err(Some(NO_T3)), Err(Some(CLOSED)), Err(None)), (read("hi\nclassroom-none\n"), read("classroom-closed"), read("sh: not found")));
        assert_eq!(LOGIN, problem("me@pc: Permission denied (publickey,password).", false));
        assert_eq!(WRONG_LOGIN, problem("me@pc: Permission denied (publickey,password).", true));
        assert_eq!(NOBODY, problem("ssh: Could not resolve hostname pc: Name or service not known", false));
        assert_eq!(NO_LOGIN, problem("ssh: connect to host pc port 22: Connection refused", false));
        assert!(LOGIN.starts_with("Log in") && WRONG_LOGIN.starts_with("Log in"), "the page looks for that");
    }
}
