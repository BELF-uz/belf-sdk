use std::process::Command;

#[test]
fn smoke_cli_runs_a_real_module_through_the_host_contract() {
    let output = Command::new(env!("CARGO_BIN_EXE_belf-module-smoke"))
        .arg(env!("CARGO_BIN_EXE_belf-module-fixture"))
        .args([
            "employee-monitoring",
            "0.1.0",
            "employee-monitoring.status",
            "{}",
        ])
        .output()
        .expect("run module smoke CLI");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["kind"], "result");
    assert_eq!(response["messageId"], "msg_smoke");
    assert_eq!(response["deviceId"], "device_smoke");
    assert_eq!(response["payload"], serde_json::json!({ "healthy": true }));
}
