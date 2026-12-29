use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::features::diagnostics::{Diagnostic, Severity};
use crate::features::editor::buffer::LspTextChange;

/// Writes a single JSON-RPC 2.0 message framed with `Content-Length` headers.
pub fn write_lsp_message(writer: &mut impl Write, payload: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(payload)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

/// Reads the next `Content-Length`-framed JSON-RPC 2.0 message from a buffered stream.
/// Returns `Ok(None)` cleanly on EOF.
pub fn read_lsp_message(reader: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut header_line = String::new();

    loop {
        header_line.clear();
        let bytes = reader.read_line(&mut header_line)?;
        if bytes == 0 {
            return Ok(None);
        }
        let trimmed = header_line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, val)) = trimmed.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
            && let Ok(len) = val.trim().parse::<usize>()
        {
            content_length = Some(len);
        }
    }

    let len = content_length.unwrap_or(0);
    if len == 0 {
        return Ok(None);
    }

    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val = serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(Some(val))
}

/// Converts a filesystem path into a standards-compliant `file://` URI.
pub fn path_to_uri(path: &Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let raw = canonical.to_string_lossy();
    let mut encoded = String::with_capacity(raw.len() + 16);
    encoded.push_str("file://");
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(b as char);
            }
            _ => encoded.push_str(&format!("%{b:02X}")),
        }
    }
    encoded
}

/// Converts a `file://` URI back into a local `PathBuf`.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let stripped = uri.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(stripped.len());
    let raw = stripped.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && i + 2 < raw.len()
            && let Ok(hex_str) = std::str::from_utf8(&raw[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex_str, 16)
        {
            bytes.push(byte);
            i += 3;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    Some(PathBuf::from(decoded))
}

/// Maps a file extension to its standard LSP `languageId`.
pub fn language_id_for_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    match ext.as_str() {
        "rs" => Some("rust"),
        "ts" | "mts" | "cts" => Some("typescript"),
        "tsx" => Some("typescriptreact"),
        "js" | "mjs" | "cjs" => Some("javascript"),
        "jsx" => Some("javascriptreact"),
        "go" => Some("go"),
        "sol" => Some("solidity"),
        "py" => Some("python"),
        "css" => Some("css"),
        _ => None,
    }
}

/// Groups closely related `languageId`s under a single server key so one TS server handles `.ts/.tsx/.js/.jsx`.
pub fn server_group_for_language(lang_id: &str) -> &'static str {
    match lang_id {
        "rust" => "rust",
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" => "typescript",
        "go" => "go",
        "solidity" => "solidity",
        "python" => "python",
        "css" => "tailwind",
        _ => "unknown",
    }
}

pub fn build_initialize_request(id: u64, root_path: &Path) -> Value {
    let root_uri = path_to_uri(root_path);
    let root_name = root_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "processId": std::process::id(),
            "clientInfo": { "name": "nimodo", "version": env!("CARGO_PKG_VERSION") },
            "rootUri": root_uri,
            "workspaceFolders": [{ "uri": root_uri, "name": root_name }],
            "capabilities": {
                "textDocument": {
                    "synchronization": {
                        "dynamicRegistration": false,
                        "didSave": true
                    },
                    "completion": {
                        "completionItem": {
                            "snippetSupport": false,
                            "documentationFormat": ["plaintext", "markdown"]
                        }
                    },
                    "hover": {
                        "contentFormat": ["plaintext", "markdown"]
                    },
                    "definition": {
                        "linkSupport": true
                    },
                    "publishDiagnostics": {
                        "relatedInformation": false
                    }
                }
            }
        }
    })
}

pub fn build_initialized_notification() -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "initialized",
        "params": {}
    })
}

pub fn build_did_open(path: &Path, lang_id: &str, version: i64, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": path_to_uri(path),
                "languageId": lang_id,
                "version": version,
                "text": text
            }
        }
    })
}

pub fn build_did_change(path: &Path, version: i64, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didChange",
        "params": {
            "textDocument": {
                "uri": path_to_uri(path),
                "version": version
            },
            "contentChanges": [{ "text": text }]
        }
    })
}

/// Builds an incremental LSP `textDocument/didChange` message using exact UTF-16 edit ranges.
pub fn build_did_change_incremental(path: &Path, version: i64, changes: &[LspTextChange]) -> Value {
    let arr: Vec<Value> = changes
        .iter()
        .map(|c| {
            json!({
                "range": {
                    "start": { "line": c.start_line, "character": c.start_utf16_col },
                    "end": { "line": c.end_line, "character": c.end_utf16_col }
                },
                "text": c.text
            })
        })
        .collect();
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didChange",
        "params": {
            "textDocument": {
                "uri": path_to_uri(path),
                "version": version
            },
            "contentChanges": arr
        }
    })
}

/// Inspects an LSP `initialize` response to determine if the server supports incremental sync (`2`).
pub fn server_supports_incremental_sync(result: &Value) -> bool {
    let Some(sync) = result
        .get("capabilities")
        .and_then(|c| c.get("textDocumentSync"))
    else {
        return false;
    };
    if let Some(kind) = sync.as_u64() {
        return kind == 2;
    }
    sync.get("change").and_then(Value::as_u64) == Some(2)
}

pub fn build_did_save(path: &Path, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didSave",
        "params": {
            "textDocument": { "uri": path_to_uri(path) },
            "text": text
        }
    })
}

pub fn build_position_request(
    id: u64,
    method: &str,
    path: &Path,
    line: usize,
    utf16_col: usize,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": {
            "textDocument": { "uri": path_to_uri(path) },
            "position": { "line": line, "character": utf16_col }
        }
    })
}

/// Converts a character index within `line_text` into a UTF-16 code unit offset (LSP standard).
pub fn char_col_to_utf16(line_text: &str, char_col: usize) -> usize {
    line_text.chars().take(char_col).map(char::len_utf16).sum()
}

/// Converts a UTF-16 code unit offset returned by an LSP server back into a Rust character column.
pub fn utf16_col_to_char(line_text: &str, utf16_col: usize) -> usize {
    let mut utf16_acc = 0usize;
    let mut char_idx = 0usize;
    for ch in line_text.chars() {
        let len16 = ch.len_utf16();
        if utf16_acc + len16 > utf16_col {
            break;
        }
        utf16_acc += len16;
        char_idx += 1;
    }
    char_idx
}

/// Parses an LSP `textDocument/publishDiagnostics` notification into `(PathBuf, Vec<Diagnostic>)`.
pub fn parse_publish_diagnostics(
    params: &Value,
    server_name: &str,
) -> Option<(PathBuf, Vec<Diagnostic>)> {
    let uri = params.get("uri")?.as_str()?;
    let path = uri_to_path(uri)?;
    let arr = params.get("diagnostics")?.as_array()?;
    let file_lines: Vec<String> = std::fs::read_to_string(&path)
        .map(|s| s.lines().map(ToString::to_string).collect())
        .unwrap_or_default();
    let mut out = Vec::with_capacity(arr.len());

    for item in arr {
        let severity = match item.get("severity").and_then(Value::as_u64).unwrap_or(1) {
            1 => Severity::Error,
            2 => Severity::Warning,
            _ => Severity::Info,
        };
        let start = item.get("range").and_then(|r| r.get("start"));
        let line = start
            .and_then(|s| s.get("line"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let raw_utf16_col = start
            .and_then(|s| s.get("character"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let col = file_lines
            .get(line)
            .map_or(raw_utf16_col, |ln| utf16_col_to_char(ln, raw_utf16_col));
        let source = item
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or(server_name)
            .to_string();
        let code = item.get("code").and_then(|c| {
            c.as_str()
                .map(ToString::to_string)
                .or_else(|| c.as_i64().map(|n| n.to_string()))
        });
        let message = item
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("LSP diagnostic")
            .lines()
            .next()
            .unwrap_or("LSP diagnostic")
            .to_string();

        out.push(Diagnostic {
            path: path.clone(),
            line,
            col,
            severity,
            source,
            code,
            message,
        });
    }
    Some((path, out))
}

#[derive(Debug, Clone)]
pub struct CompletionCandidate {
    pub label: String,
    pub insert_text: String,
    pub detail: String,
    pub kind: CompletionKind,
    pub documentation: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Function,
    Method,
    Field,
    Variable,
    Struct,
    Enum,
    Module,
    Keyword,
    Constant,
    Snippet,
    Text,
}

impl CompletionKind {
    pub fn from_lsp(kind: u64) -> Self {
        match kind {
            2 => Self::Method,
            3 | 4 => Self::Function,
            5 | 10 => Self::Field,
            6 => Self::Variable,
            7 | 8 | 22 | 23 => Self::Struct,
            9 => Self::Module,
            13 | 20 => Self::Enum,
            14 => Self::Keyword,
            15 => Self::Snippet,
            21 => Self::Constant,
            _ => Self::Text,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Method => "mt",
            Self::Field => "fd",
            Self::Variable => "vr",
            Self::Struct => "ty",
            Self::Enum => "en",
            Self::Module => "md",
            Self::Keyword => "kw",
            Self::Constant => "cn",
            Self::Snippet => "sn",
            Self::Text => "tx",
        }
    }
}

pub fn parse_completion_response(result: &Value) -> Vec<CompletionCandidate> {
    let items = if let Some(arr) = result.as_array() {
        arr.as_slice()
    } else if let Some(arr) = result.get("items").and_then(Value::as_array) {
        arr.as_slice()
    } else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(items.len().min(80));
    for item in items.iter().take(120) {
        let Some(label) = item.get("label").and_then(Value::as_str) else {
            continue;
        };
        let raw_insert = item
            .get("textEdit")
            .and_then(|te| te.get("newText"))
            .and_then(Value::as_str)
            .or_else(|| item.get("insertText").and_then(Value::as_str))
            .unwrap_or(label);
        let insert_text = strip_snippet_placeholders(raw_insert);
        let detail = item
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        let kind = CompletionKind::from_lsp(item.get("kind").and_then(Value::as_u64).unwrap_or(1));
        let documentation = extract_markup(item.get("documentation"));

        out.push(CompletionCandidate {
            label: label.to_string(),
            insert_text,
            detail,
            kind,
            documentation,
        });
    }
    out
}

pub fn parse_hover_response(result: &Value) -> Option<String> {
    let contents = result.get("contents")?;
    let text = extract_markup(Some(contents));
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

pub fn parse_definition_response(result: &Value) -> Option<(PathBuf, usize, usize)> {
    let first = if let Some(arr) = result.as_array() {
        arr.first()?
    } else if result.is_object() {
        result
    } else {
        return None;
    };

    // Supports both `Location` (`uri` + `range`) and `LocationLink` (`targetUri` + `targetSelectionRange`).
    let uri = first
        .get("uri")
        .or_else(|| first.get("targetUri"))
        .and_then(Value::as_str)?;
    let path = uri_to_path(uri)?;
    let start = first
        .get("range")
        .or_else(|| first.get("targetSelectionRange"))
        .or_else(|| first.get("targetRange"))
        .and_then(|r| r.get("start"))?;
    let line = start.get("line").and_then(Value::as_u64).unwrap_or(0) as usize;
    let col = start.get("character").and_then(Value::as_u64).unwrap_or(0) as usize;
    Some((path, line, col))
}

fn extract_markup(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    if let Some(s) = v.get("value").and_then(Value::as_str) {
        return s.to_string();
    }
    if let Some(arr) = v.as_array() {
        return arr
            .iter()
            .map(|el| extract_markup(Some(el)))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n---\n");
    }
    String::new()
}

/// Cleans LSP snippet markers like `foo(${1:bar}, $0)` into clean plain text `foo(bar, )`.
pub fn strip_snippet_placeholders(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '{' {
                // `${1:default}` -> extract `default`
                i += 2;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i < chars.len() && chars[i] == ':' {
                    i += 1;
                    let mut depth = 1usize;
                    while i < chars.len() && depth > 0 {
                        if chars[i] == '{' {
                            depth += 1;
                            out.push(chars[i]);
                        } else if chars[i] == '}' {
                            depth -= 1;
                            if depth > 0 {
                                out.push(chars[i]);
                            }
                        } else {
                            out.push(chars[i]);
                        }
                        i += 1;
                    }
                    continue;
                }
                while i < chars.len() && chars[i] != '}' {
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
                continue;
            }
            if chars[i + 1].is_ascii_digit() {
                i += 2;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frames_and_reads_jsonrpc_roundtrip() {
        let msg = json!({"jsonrpc": "2.0", "id": 7, "method": "ping"});
        let mut wire = Vec::new();
        write_lsp_message(&mut wire, &msg).expect("write");
        let mut reader = Cursor::new(wire);
        let decoded = read_lsp_message(&mut reader).expect("read").expect("some");
        assert_eq!(decoded, msg);
    }

    #[test]
    fn uri_roundtrips_paths_with_spaces() {
        let uri = "file:///tmp/my%20project/src/main.rs";
        let path = uri_to_path(uri).expect("decode");
        assert_eq!(path, PathBuf::from("/tmp/my project/src/main.rs"));
    }

    #[test]
    fn strips_lsp_snippet_placeholders() {
        assert_eq!(
            strip_snippet_placeholders("checked_add(${1:rhs})$0"),
            "checked_add(rhs)"
        );
    }

    #[test]
    fn roundtrips_utf16_and_char_columns_with_emojis() {
        let line = "let rocket = \"🚀\"; // ok";
        // "🚀" is 1 Rust char but 2 UTF-16 code units!
        let char_col_after_rocket = 15; // index of closing `"`
        let utf16 = char_col_to_utf16(line, char_col_after_rocket);
        assert_eq!(utf16, 16);
        assert_eq!(utf16_col_to_char(line, utf16), char_col_after_rocket);
    }

    #[test]
    fn detects_incremental_sync_capability() {
        let cap_num = json!({ "capabilities": { "textDocumentSync": 2 } });
        let cap_obj = json!({ "capabilities": { "textDocumentSync": { "change": 2 } } });
        let cap_full = json!({ "capabilities": { "textDocumentSync": 1 } });
        assert!(server_supports_incremental_sync(&cap_num));
        assert!(server_supports_incremental_sync(&cap_obj));
        assert!(!server_supports_incremental_sync(&cap_full));
    }
}
