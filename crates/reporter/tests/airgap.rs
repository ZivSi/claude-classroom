//! The program is airgapped: nothing goes to the internet (CLAUDE.md). This reads our own source, so that new code cannot change that unseen.
//! If it fails, do not just add to the lists: first make sure that the new thing stays in the local network (`classroom_core::near`).

use std::path::Path;

/// Whoever opens a connection, and the only files that may: to this computer, or through `near`.
const DOORS: [(&str, &[&str]); 11] = [
    ("TcpStream::connect", &["app/src/services/hub_server.rs", "reporter/src/hub_link.rs", "reporter/src/plugin/server.rs", "reporter/src/t3_api.rs"]),
    ("TcpListener::bind", &["app/src/services/hub_server.rs", "reporter/src/plugin/mod.rs", "reporter/src/plugin/server.rs"]),
    ("UdpSocket::bind", &["app/src/services/net.rs", "reporter/src/local_name.rs"]),
    // Asks a name server, only for a name that the person has confirmed.
    ("ToSocketAddrs", &["reporter/src/local_name.rs"]),
    ("to_socket_addrs", &["reporter/src/local_name.rs"]),
    ("ask_name_server", &["reporter/src/local_name.rs", "reporter/src/plugin/remote.rs"]),
    ("is_confirmed: true", &[]),
    ("socket2", &[]),
    // The person's own ssh, only to a computer whose name they have typed, and only after `near`.
    ("find_in(\"ssh\"", &["reporter/src/plugin/ssh.rs"]),
    ("ssh.pair(", &["reporter/src/plugin/remote.rs"]),
    ("WebSocket", &["reporter/src/t3_api.rs"]), // T3 Code's own, on 127.0.0.1.
];

/// Ways of Windows and of other programs that nobody needs here.
const NEVER: [&str; 13] = [
    "WinHttp", "WinInet", "InternetOpen", "URLDownload", "WSASocket", "WSAConnect", "\"curl", "\"wget", "Invoke-WebRequest", "DownloadFile", "RTCPeer", "sendBeacon", "importScripts",
];

/// How setups and scripts fetch things, in small letters.
const FETCH: [&str; 12] =
    ["://", "nsisdl", "inetc", "curl", "wget", "invoke-webrequest", "downloadfile", "start-bitstransfer", "certutil", "urllib", "npm ", "pip "];

/// These two know the names of programs that Claude runs, only to compare them. They start nothing.
const KNOW_NAMES: [&str; 2] = ["core/src/trouble.rs", "core/src/plan.rs"];

/// All addresses that may stand in the program: this computer, the person's own app, and two names of formats, which nobody opens.
const ADDRESSES: [&str; 7] = ["127.0.0.1", "localhost", "{", ": ", "www.w3.org/2000/svg", "www.apple.com/DTDs/PropertyList-1.0.dtd", "\""];

/// Everything we build on. None of them opens a connection by itself.
const PACKAGES: &[&str] = &[
    "aead", "aes", "aes-gcm", "bitflags", "block-buffer", "cfg-if", "cipher", "classroom-core", "classroom-gfx", "classroom-note", "classroom-scene",
    "classroom-web", "claude-classroom", "claude-reporter", "cmov", "cpubits", "cpufeatures", "crypto-common", "ctr", "ctutils", "errno",
    "gethostname", "getrandom", "ghash", "hybrid-array", "inout", "itoa", "libc", "linux-raw-sys", "memchr", "polyval", "proc-macro2",
    "quote", "r-efi", "rustix", "serde", "serde_core", "serde_derive", "serde_json", "syn", "typenum", "unicode-ident", "universal-hash",
    "windows-link", "windows-sys", "x11rb", "x11rb-protocol", "zmij",
];

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Every file of the program itself: its name from `crates` on, and its text without tests and remarks.
fn sources() -> Vec<(String, String)> {
    fn walk(folder: &Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                if !["/tests", "/examples", "/target"].iter().any(|end| name.ends_with(end)) {
                    walk(&path, found);
                }
            } else if [".rs", ".js", ".html", ".css"].iter().any(|end| name.ends_with(end)) && !name.ends_with("/tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let text = text.split("\nmod tests {").next().unwrap();
                let lines: Vec<&str> = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
                let name = name.rsplit_once("/../../").unwrap().1.trim_start_matches("crates/").to_owned();
                found.push((name, lines.join("\n")));
            }
        }
    }
    let mut found = Vec::new();
    walk(&root().join("crates"), &mut found);
    walk(&root().join("plugin/page"), &mut found);
    assert!(found.len() > 80, "{}", found.len());
    found
}

#[test]
fn only_known_code_opens_connections() {
    for (name, text) in sources() {
        for (door, may) in DOORS {
            assert!(!text.contains(door) || may.contains(&name.as_str()), "{name}: {door}");
        }
        let knows_names = KNOW_NAMES.contains(&name.as_str());
        assert!(!knows_names || !text.contains("Command"), "{name}");
        for word in NEVER {
            assert!(!text.contains(word) || knows_names && matches!(word, "\"curl" | "\"wget"), "{name}: {word}");
        }
    }
}

#[test]
fn no_website_stands_in_the_program() {
    for (name, text) in sources() {
        for scheme in ["http://", "https://", "ws://", "wss://"] {
            for (at, _) in text.match_indices(scheme) {
                let rest = &text[at + scheme.len()..];
                // "127.0.0.1.example.com" and "localhost@example.com" are other computers.
                let word = |c: char| c.is_ascii_alphanumeric();
                let ends = |a: &str| !a.ends_with(word) || !rest[a.len()..].starts_with(|c: char| word(c) || "-.@".contains(c));
                assert!(ADDRESSES.iter().any(|a| rest.starts_with(a) && ends(a)), "{name}: {scheme}{}", rest.lines().next().unwrap());
            }
        }
    }
}

/// A browser also takes addresses without "http:", and files from anywhere.
#[test]
fn the_page_loads_only_its_own_files() {
    for (name, text) in sources().into_iter().filter(|(name, _)| name.contains("plugin/page/")) {
        // Its own font lies beside it, and is the only one.
        let text = text.replacen("url(font.woff2)", "", 1);
        for word in ["\"//", "'//", "`//", "=//", "(//", "url(", "@import", "import(", "http-equiv", "srcset"] {
            assert!(!text.contains(word), "{name}: {word}");
        }
    }
}

/// The setups and the scripts that build them run on real computers too.
#[test]
fn setups_and_scripts_fetch_nothing() {
    for folder in ["installer", "scripts"] {
        for entry in std::fs::read_dir(root().join(folder)).unwrap() {
            let path = entry.unwrap().path();
            let Ok(text) = std::fs::read_to_string(&path) else { continue }; // A picture.
            let text = text.to_lowercase();
            for word in FETCH {
                assert!(!text.contains(word), "{}: {word}", path.display());
            }
        }
    }
}

#[test]
fn no_new_package_came_along() {
    let lock = std::fs::read_to_string(root().join("Cargo.lock")).unwrap();
    for name in lock.lines().filter_map(|l| l.strip_prefix("name = \"")?.strip_suffix('"')) {
        assert!(PACKAGES.contains(&name), "{name}");
    }
}
