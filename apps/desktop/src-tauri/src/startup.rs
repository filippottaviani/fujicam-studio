//! Startup source selection for the desktop app.
//!
//! Hardware-free development and demos can be launched without touching any
//! UI control:
//!
//! ```text
//! fujicam-studio --mock                   # simulated X-T30 PTP session
//! fujicam-studio --test-pattern           # built-in 4:3 calibration chart
//! fujicam-studio --source "uvc:USB Capture"
//! FUJICAM_SOURCE=test-pattern fujicam-studio
//! FUJICAM_MOCK=1 fujicam-studio
//! ```

use fujicam_sources::SourceSelection;

pub const SOURCE_ENV: &str = "FUJICAM_SOURCE";
pub const MOCK_ENV: &str = "FUJICAM_MOCK";

const SOURCE_HELP: &str =
    "Sorgenti valide: auto-usb, test-pattern (alias: chart, pattern), mock-xt30 (alias: mock), \
     usb:<device_id>, uvc:<device_name>, wifi:<ip>";

/// Parses a human-friendly source alias used by `--source` and `FUJICAM_SOURCE`.
pub fn parse_source_value(raw: &str) -> Result<SourceSelection, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("Sorgente vuota. {SOURCE_HELP}"));
    }

    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "auto" | "auto-usb" | "auto_usb" | "usb" => return Ok(SourceSelection::AutoUsb),
        "mock" | "mock-xt30" | "mock_xt30" | "mockxt30" => return Ok(SourceSelection::MockXt30),
        "chart" | "pattern" | "test-pattern" | "test_pattern" | "testpattern" => {
            return Ok(SourceSelection::TestPattern)
        }
        _ => {}
    }

    if lower.starts_with("uvc:") {
        let device_name = trimmed[4..].trim();
        if device_name.is_empty() {
            return Err("Nome dispositivo UVC mancante dopo `uvc:`.".into());
        }
        return Ok(SourceSelection::UvcCapture {
            device_name: device_name.to_string(),
        });
    }
    if lower.starts_with("wifi:") {
        let ip = trimmed[5..].trim();
        if ip.is_empty() {
            return Err("Indirizzo IP mancante dopo `wifi:`.".into());
        }
        return Ok(SourceSelection::WifiPtpip { ip: ip.to_string() });
    }
    if lower.starts_with("usb:") {
        let device_id = trimmed[4..].trim();
        if device_id.is_empty() {
            return Err("Device ID mancante dopo `usb:`.".into());
        }
        return Ok(SourceSelection::UsbDevice {
            device_id: device_id.to_string(),
        });
    }

    Err(format!("Sorgente sconosciuta `{trimmed}`. {SOURCE_HELP}"))
}

/// Extracts the first source-related CLI argument, ignoring unrelated flags
/// (for example macOS launch arguments such as `-psn_...`).
pub fn source_from_args<I>(args: I) -> Result<Option<SourceSelection>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--mock" | "--mock-xt30" => return Ok(Some(SourceSelection::MockXt30)),
            "--test-pattern" | "--chart" => return Ok(Some(SourceSelection::TestPattern)),
            "--source" | "-s" => {
                let value = iter
                    .next()
                    .ok_or_else(|| format!("Opzione `{arg}` richiede un valore. {SOURCE_HELP}"))?;
                return parse_source_value(&value).map(Some);
            }
            _ => {
                if let Some(value) = arg.strip_prefix("--source=") {
                    return parse_source_value(value).map(Some);
                }
            }
        }
    }
    Ok(None)
}

fn is_truthy(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// Resolves the initial source with priority:
/// CLI flag/argument > `FUJICAM_SOURCE` > `FUJICAM_MOCK` > `AutoUsb`.
pub fn resolve_startup_source<I>(
    args: I,
    env_source: Option<&str>,
    env_mock: Option<&str>,
) -> Result<SourceSelection, String>
where
    I: IntoIterator<Item = String>,
{
    if let Some(cli_source) = source_from_args(args)? {
        return Ok(cli_source);
    }

    if let Some(raw) = env_source.map(str::trim).filter(|value| !value.is_empty()) {
        return parse_source_value(raw);
    }

    if env_mock.map(is_truthy).unwrap_or(false) {
        return Ok(SourceSelection::MockXt30);
    }

    Ok(SourceSelection::AutoUsb)
}

/// Convenience wrapper reading the current process arguments and environment.
pub fn startup_source_from_process() -> Result<SourceSelection, String> {
    let args = std::env::args().skip(1);
    let env_source = std::env::var(SOURCE_ENV).ok();
    let env_mock = std::env::var(MOCK_ENV).ok();
    resolve_startup_source(args, env_source.as_deref(), env_mock.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn defaults_to_auto_usb_without_flags_or_env() {
        let source = resolve_startup_source(args(&[]), None, None).unwrap();
        assert_eq!(source, SourceSelection::AutoUsb);
    }

    #[test]
    fn parses_mock_and_chart_flags() {
        assert_eq!(
            resolve_startup_source(args(&["--mock"]), None, None).unwrap(),
            SourceSelection::MockXt30
        );
        assert_eq!(
            resolve_startup_source(args(&["--mock-xt30"]), None, None).unwrap(),
            SourceSelection::MockXt30
        );
        assert_eq!(
            resolve_startup_source(args(&["--test-pattern"]), None, None).unwrap(),
            SourceSelection::TestPattern
        );
        assert_eq!(
            resolve_startup_source(args(&["--chart"]), None, None).unwrap(),
            SourceSelection::TestPattern
        );
    }

    #[test]
    fn parses_source_aliases_and_prefixed_values() {
        assert_eq!(
            parse_source_value("chart").unwrap(),
            SourceSelection::TestPattern
        );
        assert_eq!(
            parse_source_value("mock").unwrap(),
            SourceSelection::MockXt30
        );
        assert_eq!(
            parse_source_value("auto-usb").unwrap(),
            SourceSelection::AutoUsb
        );
        assert_eq!(
            parse_source_value("uvc:Elgato Cam Link 4K").unwrap(),
            SourceSelection::UvcCapture {
                device_name: "Elgato Cam Link 4K".into()
            }
        );
        assert_eq!(
            parse_source_value("wifi:192.168.0.1").unwrap(),
            SourceSelection::WifiPtpip {
                ip: "192.168.0.1".into()
            }
        );
        assert_eq!(
            parse_source_value("usb:\\\\?\\usb#vid_04cb&pid_02e3").unwrap(),
            SourceSelection::UsbDevice {
                device_id: "\\\\?\\usb#vid_04cb&pid_02e3".into()
            }
        );
    }

    #[test]
    fn parses_source_flag_with_space_and_equals() {
        assert_eq!(
            resolve_startup_source(args(&["--source", "uvc:USB Capture"]), None, None).unwrap(),
            SourceSelection::UvcCapture {
                device_name: "USB Capture".into()
            }
        );
        assert_eq!(
            resolve_startup_source(args(&["--source=mock-xt30"]), None, None).unwrap(),
            SourceSelection::MockXt30
        );
        assert_eq!(
            resolve_startup_source(args(&["-s", "test-pattern"]), None, None).unwrap(),
            SourceSelection::TestPattern
        );
    }

    #[test]
    fn env_vars_work_and_cli_takes_priority() {
        assert_eq!(
            resolve_startup_source(args(&[]), Some("chart"), None).unwrap(),
            SourceSelection::TestPattern
        );
        assert_eq!(
            resolve_startup_source(args(&[]), None, Some("1")).unwrap(),
            SourceSelection::MockXt30
        );
        assert_eq!(
            resolve_startup_source(args(&[]), Some("chart"), Some("1")).unwrap(),
            SourceSelection::TestPattern
        );
        assert_eq!(
            resolve_startup_source(args(&["--mock"]), Some("chart"), None).unwrap(),
            SourceSelection::MockXt30
        );
    }

    #[test]
    fn ignores_unrelated_args_and_rejects_invalid_values() {
        assert_eq!(
            resolve_startup_source(args(&["-psn_0_123456", "--some-other-flag"]), None, None)
                .unwrap(),
            SourceSelection::AutoUsb
        );
        assert!(parse_source_value("bogus").is_err());
        assert!(parse_source_value("uvc:").is_err());
        assert!(parse_source_value("wifi:").is_err());
        assert!(parse_source_value("usb:").is_err());
        assert!(resolve_startup_source(args(&["--source"]), None, None).is_err());
    }
}
