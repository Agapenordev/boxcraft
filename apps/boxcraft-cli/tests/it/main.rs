use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn cli_and_read_only_rpc_share_inventory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lab.json");
    let cli = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_boxcraft-cli"));
        command.arg("--library").arg(&path);
        command
    };
    let create = cli().args(["create", "Sandbox", "--network", "host-only"]).output().unwrap();
    assert!(create.status.success());
    let machine: Value = serde_json::from_slice(&create.stdout).unwrap();
    let id = machine["id"].as_str().unwrap();
    assert!(cli().args(["edit", id, "--cpus", "4"]).output().unwrap().status.success());
    assert!(!cli().args(["create", "sandbox"]).output().unwrap().status.success());

    let mut server = cli().arg("rpc").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut input = server.stdin.take().unwrap();
    input
        .write_all(
            br#"{"jsonrpc":"2.0","method":"host.info"}
{"jsonrpc":"2.0","method":"machine.list","id":1}
{"jsonrpc":"2.0","method":"machine.remove","id":2}
{
"#,
        )
        .unwrap();
    drop(input);
    let output = server.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies: Vec<Value> =
        std::str::from_utf8(&output.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["result"][0]["config"]["cpus"], 4);
    assert_eq!(replies[0]["result"][0]["config"]["network"], "host-only");
    assert_eq!(replies[1]["error"]["code"], -32601);
    assert_eq!(replies[2]["error"]["code"], -32700);
    assert!(cli().args(["remove", id]).output().unwrap().status.success());
    assert_eq!(cli().arg("list").output().unwrap().stdout, b"[]\n");
}

#[test]
fn installer_suggestions_respect_overrides_and_do_not_store_paths() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lab.json");
    let iso = dir.path().join("ubuntu-24.04-live-server-amd64.iso");
    std::fs::write(&iso, []).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_boxcraft-cli"))
        .arg("--library")
        .arg(&path)
        .args(["create", "lab", "--iso"])
        .arg(&iso)
        .args(["--cpus", "6"])
        .output()
        .unwrap();
    assert!(result.status.success());
    let machine: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(machine["config"]["name"], "lab");
    assert_eq!(machine["config"]["guest"], "Ubuntu Server");
    assert_eq!(machine["config"]["cpus"], 6);
    assert!(!std::fs::read_to_string(&path).unwrap().contains(".iso"));
}
