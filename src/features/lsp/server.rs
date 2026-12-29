use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use serde_json::{Value, json};

use crate::features::lsp::protocol::{read_lsp_message, write_lsp_message};
use crate::shared::path::binary_exists;

/// Message pushed from a language server reader thread back to the workbench.
#[derive(Debug)]
pub struct IncomingServerMessage {
    pub group: String,
    pub server_name: String,
    pub payload: Value,
}

/// Running language server process bridged over non-blocking channels.
pub struct LspServerProcess {
    pub name: String,
    pub initialized: bool,
    pub incremental_sync: bool,
    pub init_request_id: u64,
    tx_out: mpsc::Sender<Value>,
    child: Child,
}

impl LspServerProcess {
    pub fn spawn(
        group: &str,
        bin: &str,
        args: &[&str],
        cwd: &Path,
        init_request_id: u64,
        incoming_tx: mpsc::Sender<IncomingServerMessage>,
        dirty: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to spawn `{bin}`: {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("`{bin}` missing stdin pipe"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("`{bin}` missing stdout pipe"))?;

        let (tx_out, rx_out) = mpsc::channel::<Value>();

        // Background writer thread.
        thread::spawn(move || {
            let mut writer = BufWriter::new(stdin);
            while let Ok(msg) = rx_out.recv() {
                if write_lsp_message(&mut writer, &msg).is_err() {
                    break;
                }
            }
        });

        // Background reader thread.
        let group_owned = group.to_string();
        let name_owned = bin.to_string();
        let tx_out_reply = tx_out.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(payload)) = read_lsp_message(&mut reader) {
                // Auto-reply to server-initiated requests (e.g. `workspace/configuration`,
                // `client/registerCapability`, `window/workDoneProgress/create`) so servers never stall.
                if payload.get("id").is_some()
                    && payload.get("method").is_some()
                    && payload.get("result").is_none()
                    && payload.get("error").is_none()
                    && let Some(req_id) = payload.get("id")
                {
                    let method = payload.get("method").and_then(Value::as_str).unwrap_or("");
                    let result = if method == "workspace/configuration" {
                        json!([{}])
                    } else {
                        Value::Null
                    };
                    let _ = tx_out_reply.send(json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": result
                    }));
                    continue;
                }

                if incoming_tx
                    .send(IncomingServerMessage {
                        group: group_owned.clone(),
                        server_name: name_owned.clone(),
                        payload,
                    })
                    .is_err()
                {
                    break;
                }
                dirty.store(true, Ordering::Release);
            }
        });

        Ok(Self {
            name: bin.to_string(),
            initialized: false,
            incremental_sync: false,
            init_request_id,
            tx_out,
            child,
        })
    }

    pub fn send(&self, msg: Value) {
        let _ = self.tx_out.send(msg);
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx_out.send(json!({
            "jsonrpc": "2.0",
            "id": 999_999,
            "method": "shutdown",
            "params": null
        }));
        let _ = self.tx_out.send(json!({
            "jsonrpc": "2.0",
            "method": "exit",
            "params": null
        }));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for LspServerProcess {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Resolves the best available LSP server binary + args for a language group.
pub fn resolve_server_command(group: &str) -> Option<(&'static str, &'static [&'static str])> {
    let candidates: &[(&str, &[&str])] = match group {
        "rust" => &[("rust-analyzer", &[])],
        "typescript" => &[
            ("vtsls", &["--stdio"]),
            ("typescript-language-server", &["--stdio"]),
        ],
        "go" => &[("gopls", &[])],
        "solidity" => &[
            ("nomicfoundation-solidity-language-server", &["--stdio"]),
            ("vscode-solidity-server", &["--stdio"]),
        ],
        "python" => &[("pyright-langserver", &["--stdio"]), ("pylsp", &[])],
        "tailwind" => &[("tailwindcss-language-server", &["--stdio"])],
        _ => &[],
    };

    for &(bin, args) in candidates {
        if binary_exists(bin) {
            return Some((bin, args));
        }
    }
    None
}
