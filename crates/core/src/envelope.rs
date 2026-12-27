//! Encrypts messages with AES-256-GCM under the pairing key. This both hides them from the rest of
//! the network and proves that the sender knows the key; the key itself is never sent.
//! Layout: nonce (12 bytes) | tag (16 bytes) | ciphertext.

use crate::{Answer, Ask, Prompt, Ready, SessionReport};
use aes_gcm::aead::AeadInOut;
use aes_gcm::{Aes256Gcm, KeyInit};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 47800;
pub const REPORT_PATH: &str = "/report";
/// The same, from a computer that wants to know whether Claude shall be asked for tips: 204 means yes, and 202 no. Apps before that
/// know only 204.
pub const REPORT_PATH_TIPS: &str = "/report?tips";
pub const MAX_BYTES: usize = 64 * 1024;
const NONCE_SIZE: usize = 12;
const TAG_SIZE: usize = 16;
const CONTEXT: &[u8] = b"claude-classroom/1";
/// Each kind of message has its own, so that none can be passed off as another.
const ASK_CONTEXT: &[u8] = b"claude-classroom/1 ask";
const ANSWER_CONTEXT: &[u8] = b"claude-classroom/1 answer";
const READY_CONTEXT: &[u8] = b"claude-classroom/1 ready";
const PROMPT_CONTEXT: &[u8] = b"claude-classroom/1 prompt";

pub type Key = [u8; 32];

/// For people to read.
pub const BAD_KEY: &str = "The pairing key must be 64 hexadecimal characters. Copy it again from the app.";

/// Why a report was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Made with another key, or not a report: 401.
    NotAReport,
    /// Made by something else that knows the key, without a session or with an unknown status: 400.
    Incomplete,
}

/// From the system's random source.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    // Without randomness nothing here would be secret, so going on is no choice. Working systems never fail here.
    getrandom::fill(&mut bytes).expect("the system has no random numbers");
    bytes
}

/// Lower case hexadecimal digits.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().flat_map(|b| [b >> 4, b & 15]).filter_map(|digit| char::from_digit(digit.into(), 16)).collect()
}

pub fn new_key() -> String {
    hex(&random_bytes::<32>())
}

/// Parses a pairing key. The error is a readable message.
pub fn parse_key(key: &str) -> Result<Key, &'static str> {
    let digits: Option<Vec<u8>> = key.trim().chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect();
    let digits = digits.filter(|d| d.len() == 64).ok_or(BAD_KEY)?;
    let mut result = [0; 32];
    for (byte, pair) in result.iter_mut().zip(digits.as_chunks().0) {
        let [high, low] = pair;
        *byte = high << 4 | low;
    }
    Ok(result)
}

pub fn seal(report: &SessionReport, key: &Key) -> Vec<u8> {
    seal_with(report, key, CONTEXT)
}

pub fn seal_ask(ask: &Ask, key: &Key) -> Vec<u8> {
    seal_with(ask, key, ASK_CONTEXT)
}

pub fn seal_answer(answer: &Answer, key: &Key) -> Vec<u8> {
    seal_with(answer, key, ANSWER_CONTEXT)
}

pub fn seal_ready(ready: &Ready, key: &Key) -> Vec<u8> {
    seal_with(ready, key, READY_CONTEXT)
}

pub fn seal_prompt(prompt: &Prompt, key: &Key) -> Vec<u8> {
    seal_with(prompt, key, PROMPT_CONTEXT)
}

/// Unlike the others, this tells the reason, for the answer of the web server.
pub fn open_report(data: &[u8], key: &Key) -> Result<SessionReport, Refusal> {
    /// What still shows that the sender knows the key and meant a report.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Incomplete {
        machine: serde_json::Value,
        session_id: serde_json::Value,
        #[serde(default)]
        status: serde_json::Value,
    }
    let plain = decrypt(data, key, CONTEXT).ok_or(Refusal::NotAReport)?;
    serde_json::from_slice(&plain).map_err(|_| match serde_json::from_slice::<Incomplete>(&plain) {
        Ok(r) if r.machine.is_null() || r.session_id.is_null() || r.status.is_i64() => Refusal::Incomplete,
        _ => Refusal::NotAReport,
    })
}

pub fn open_ask(data: &[u8], key: &Key) -> Option<Ask> {
    open_with(data, key, ASK_CONTEXT)
}

pub fn open_answer(data: &[u8], key: &Key) -> Option<Answer> {
    open_with(data, key, ANSWER_CONTEXT)
}

pub fn open_ready(data: &[u8], key: &Key) -> Option<Ready> {
    open_with(data, key, READY_CONTEXT)
}

pub fn open_prompt(data: &[u8], key: &Key) -> Option<Prompt> {
    open_with(data, key, PROMPT_CONTEXT)
}

fn seal_with<T: Serialize>(message: &T, key: &Key, context: &[u8]) -> Vec<u8> {
    let nonce = random_bytes::<NONCE_SIZE>();
    let mut result = Vec::with_capacity(1024);
    result.extend_from_slice(&nonce);
    result.extend_from_slice(&[0; TAG_SIZE]);
    // Our own types always fit into JSON, and a Vec takes everything.
    let _ = serde_json::to_writer(&mut result, message);
    let (head, text) = result.split_at_mut(NONCE_SIZE + TAG_SIZE);
    if let Ok(tag) = Aes256Gcm::new(key.into()).encrypt_inout_detached(&nonce.into(), context, text.into()) {
        head[NONCE_SIZE..].copy_from_slice(&tag);
        return result;
    }
    Vec::new() // Only for more than 64 GB. Never send what is not encrypted.
}

fn decrypt(data: &[u8], key: &Key, context: &[u8]) -> Option<Vec<u8>> {
    let (nonce, rest) = data.split_first_chunk::<NONCE_SIZE>()?;
    let (tag, text) = rest.split_first_chunk::<TAG_SIZE>()?;
    let mut plain = text.to_vec();
    Aes256Gcm::new(key.into()).decrypt_inout_detached(nonce.into(), context, plain.as_mut_slice().into(), tag.into()).ok()?;
    Some(plain)
}

fn open_with<T: DeserializeOwned>(data: &[u8], key: &Key, context: &[u8]) -> Option<T> {
    serde_json::from_slice(&decrypt(data, key, context)?).ok()
}
