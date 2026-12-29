use serde_json::Value;
use std::process::Command;

#[test]
fn probe_mock_json_matches_contract() {
    let bin = env!("CARGO_BIN_EXE_fujicam-cli");
    let output = Command::new(bin)
        .args(["probe", "--mock", "--json", "--bench-secs", "0"])
        .output()
        .expect("run fujicam-cli probe --mock --json");

    assert!(
        output.status.success(),
        "fujicam-cli failed (status={:?}): stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let json: Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON");

    let transport_name = json["transport_name"]
        .as_str()
        .expect("transport_name must be a string");
    assert!(
        transport_name.contains("MockXt30"),
        "expected transport_name to contain MockXt30, got {transport_name}"
    );

    assert_eq!(json["connection_mode"].as_str(), Some("webcam_or_tether"));
    assert_eq!(json["device_info"]["model"].as_str(), Some("X-T30"));
    assert_eq!(
        json["device_info"]["manufacturer"].as_str(),
        Some("FUJIFILM")
    );
    assert_eq!(json["battery_percent"].as_u64(), Some(84));
    assert_eq!(json["liveview_capable"].as_bool(), Some(true));

    let props = json["properties"]
        .as_array()
        .expect("properties must be an array");
    assert!(!props.is_empty(), "properties must not be empty");

    let has_battery = props
        .iter()
        .any(|p| p["property_name"].as_str() == Some("BatteryLevel"));
    let has_priority = props
        .iter()
        .any(|p| p["property_name"].as_str() == Some("FujiPriorityMode"));
    assert!(has_battery, "expected BatteryLevel property in probe report");
    assert!(
        has_priority,
        "expected FujiPriorityMode property in probe report"
    );
}
