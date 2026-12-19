use boxcraft_engine::{Host, Manager};
use craft_jsonrpc::{Limits, LineError, ParseError, Request, RpcError, parse_json, process, read_line};
use serde_json::{Value, json};
use std::io::{self, Write};

pub fn serve(mut manager: Manager) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let limits = Limits { max_message_bytes: 65536, max_batch_items: 4, ..Limits::default() };
    loop {
        let line = match read_line(&mut input, limits.max_message_bytes) {
            Ok(Some(line)) => line,
            Ok(None) => return Ok(()),
            Err(LineError::Io(err)) => return Err(err),
            Err(LineError::TooLong) => {
                writeln!(output, "{}", ParseError::MessageTooLarge.error_response())?;
                return output.flush();
            }
        };
        let reply = parse_json(&line, limits)
            .and_then(|value| process(&value, limits, |request| dispatch(&mut manager, request), |_| {}))
            .unwrap_or_else(|err| Some(err.error_response()));
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
}

fn dispatch(manager: &mut Manager, request: Request<'_>) -> Result<Value, RpcError> {
    if request.params.is_some_and(|v| v != &json!({}) && v != &json!([])) {
        return Err(RpcError::new(-32602, "No parameters expected"));
    }
    match request.method {
        "host.info" => Ok(json!(Host::probe())),
        "machine.list" => {
            manager.reload().map_err(|err| RpcError::new(-32603, err.to_string()))?;
            Ok(json!(manager.machines()))
        }
        _ => Err(RpcError::new(-32601, "Method not found")),
    }
}
