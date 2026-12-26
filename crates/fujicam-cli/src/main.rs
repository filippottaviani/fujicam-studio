use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use fujicam_ptp::{
    builtin_xt30_recipes, discover_usb_cameras, open_first_usb_camera, CameraConnectionMode,
    CameraSession, FujiCustomRecipe, FujiWifiPtpipTransport, MockXt30Transport,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zune_jpeg::JpegDecoder;

#[derive(Parser)]
#[command(
    name = "fujicam-cli",
    version,
    about = "Strumento diagnostico, hardware probe PTP e gestione ricette per Fujifilm X-T30 e Serie X"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Elenca tutte le fotocamere Fujifilm rilevate via Windows WPD (Zero-Zadig)
    Devices,
    /// Ispeziona firmware, comandi PTP, DeviceProperties sbloccabili e misura FPS Live View
    Probe {
        /// Usa il simulatore X-T30 interno invece dell'hardware USB reale
        #[arg(long)]
        mock: bool,
        /// Connetti via Wi-Fi PTP/IP (192.168.0.1:55740) invece che via USB
        #[arg(long)]
        wifi: bool,
        /// Emetti il report completo in formato JSON
        #[arg(long)]
        json: bool,
        /// Durata del benchmark MJPEG Live View in secondi (0 per saltare)
        #[arg(long, default_value_t = 3)]
        bench_secs: u64,
    },
    /// Esporta o visualizza le ricette pellicola X-Trans IV (C1-C7)
    Recipes {
        /// File JSON di destinazione per esportare il pacchetto ricette
        #[arg(long)]
        export: Option<PathBuf>,
    },
    /// Diagnostica sicura degli opcode Live View reali sul firmware della camera collegata
    TestLv,
    /// Testa la sequenza di avvio stream MJPEG nativo (0xD207/0xD21C/0x101C/0x900C -> 0x1009)
    TestStream,
    /// Verifica in sola lettura se la camera risponde a proprieta PTP di fuoco non dichiarate
    TestFocus,
    /// Misura gli FPS reali per ogni combinazione di 0xD174 (risoluzione) e 0xD173 (qualita)
    BenchModes,
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cli = Cli::parse();
    match cli.command {
        Commands::Devices => cmd_devices(),
        Commands::Probe {
            mock,
            wifi,
            json,
            bench_secs,
        } => cmd_probe(mock, wifi, json, bench_secs),
        Commands::Recipes { export } => cmd_recipes(export),
        Commands::TestLv => cmd_test_lv(),
        Commands::TestStream => cmd_test_stream(),
        Commands::TestFocus => cmd_test_focus(),
        Commands::BenchModes => cmd_bench_modes(),
    }
}

fn cmd_devices() -> Result<()> {
    let cams = discover_usb_cameras()?;
    if cams.is_empty() {
        println!("Nessuna fotocamera Fujifilm rilevata via USB/WPD.");
        println!("Suggerimento: accendi la X-T30 con impostazione USB -> X WEBCAM e cavo USB-C dati.");
    } else {
        println!("Fotocamere Fujifilm rilevate ({}):", cams.len());
        for (idx, cam) in cams.iter().enumerate() {
            println!(
                "  [{}] {} (VID: 0x{:04X}, PID: 0x{:04X}) via {}\n      ID: {}",
                idx + 1,
                cam.model_hint,
                cam.vendor_id,
                cam.product_id,
                cam.transport_kind,
                cam.device_id
            );
        }
    }
    Ok(())
}

fn cmd_probe(mock: bool, wifi: bool, json: bool, bench_secs: u64) -> Result<()> {
    let session = if mock {
        CameraSession::open(Arc::new(MockXt30Transport::new(
            CameraConnectionMode::WebcamOrTether,
        )))?
    } else if wifi {
        let transport = FujiWifiPtpipTransport::connect_default("FujiCam Studio CLI")?;
        CameraSession::open(Arc::new(transport))?
    } else {
        open_first_usb_camera()?
    };

    let report = session.probe_report();
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("=== FujiCam Studio Hardware Probe ===");
        println!("Trasporto      : {}", report.transport_name);
        println!(
            "Fotocamera     : {} {} (FW {})",
            report.device_info.manufacturer,
            report.device_info.model,
            report.device_info.device_version
        );
        println!("Seriale        : {}", report.device_info.serial_number);
        println!("Modalità USB   : {:?}", report.connection_mode);
        println!(
            "Batteria       : {}",
            report
                .battery_percent
                .map(|b| format!("{b}%"))
                .unwrap_or_else(|| "N/D".into())
        );
        println!(
            "Opcodes PTP    : {} supportati",
            report.device_info.operations_supported.len()
        );
        println!("Proprietà PTP  : {} lette", report.properties.len());
        for p in &report.properties {
            let rw = if p.writable { "RW" } else { "RO" };
            println!(
                "  - 0x{:04X} ({:<24}) [{}] = {:?}",
                p.property_code, p.property_name, rw, p.current_value
            );
        }
    }

    if bench_secs > 0 && report.liveview_capable {
        session.start_liveview_stream()?;
        let start = Instant::now();
        let deadline = Duration::from_secs(bench_secs);
        let mut buf = Vec::with_capacity(256 * 1024);
        let mut frames = 0u64;
        let mut total_bytes = 0usize;
        let mut last_dims = (0usize, 0usize);

        while start.elapsed() < deadline {
            session.capture_liveview_jpeg(&mut buf)?;
            total_bytes += buf.len();
            let mut dec = JpegDecoder::new(&buf);
            dec.decode_headers()
                .context("Header MJPEG non valido ricevuto dalla fotocamera")?;
            if let Some(info) = dec.info() {
                last_dims = (info.width as usize, info.height as usize);
            }
            frames += 1;
        }

        let secs = start.elapsed().as_secs_f64().max(0.001);
        let fps = frames as f64 / secs;
        let mbps = (total_bytes as f64 * 8.0) / (secs * 1_000_000.0);
        if !json {
            println!(
                "\n=== Benchmark Live View ({:.1}s) ===\nRisoluzione stream : {}x{}\nFrame catturati    : {} ({:.1} FPS)\nBitrate MJPEG      : {:.2} Mbps",
                secs, last_dims.0, last_dims.1, frames, fps, mbps
            );
        }
    }

    Ok(())
}

fn cmd_test_lv() -> Result<()> {
    let session = open_first_usb_camera()?;
    let info = session.device_info().clone();
    println!(
        "=== Live View Protocol Probe: {} {} (FW {}) ===",
        info.manufacturer, info.model, info.device_version
    );

    println!("\n[1] Letture GetDevicePropValue (0x1015) su tutte le proprieta:");
    for &p in &info.device_properties_supported {
        match session.raw_read(0x1015, &[p as u32]) {
            Ok((rc, data)) => {
                let preview: String = data
                    .iter()
                    .take(16)
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                println!("  Prop 0x{p:04X}: RC=0x{rc:04X} ({} byte) [{preview}]", data.len());
            }
            Err(e) => println!("  Prop 0x{p:04X}: ERR {e}"),
        }
    }

    println!("\n[2] GetObjectHandles (0x1007, 0xFFFFFFFF, 0, 0):");
    match session.raw_read(0x1007, &[0xFFFF_FFFF, 0, 0]) {
        Ok((rc, data)) => println!(
            "  RC=0x{rc:04X} ({} byte) {:?}",
            data.len(),
            &data[..data.len().min(32)]
        ),
        Err(e) => println!("  ERR {e}"),
    }

    println!("\n[3] GetObject (0x1009) candidati Live View:");
    for handle in [0x8000_0001u32, 0x0000_0000, 0x0000_0001, 0x0000_0002, 0xFFFF_FFFF] {
        match session.raw_read(0x1009, &[handle]) {
            Ok((rc, data)) => {
                let has_soi = data.windows(2).take(512).position(|w| w[0] == 0xFF && w[1] == 0xD8);
                println!(
                    "  Handle 0x{handle:08X}: RC=0x{rc:04X} ({} byte) JPEG_SOI={:?}",
                    data.len(),
                    has_soi
                );
            }
            Err(e) => println!("  Handle 0x{handle:08X}: ERR {e}"),
        }
    }

    println!("\n[4] Check vendor opcode 0x901D (read):");
    match session.raw_read(0x901D, &[]) {
        Ok((rc, data)) => println!(
            "  0x901D: RC=0x{rc:04X} ({} byte) {:?}",
            data.len(),
            &data[..data.len().min(24)]
        ),
        Err(e) => println!("  0x901D: ERR {e}"),
    }

    println!("\n[5] Check InitiateOpenCapture/Movie (0x900C) + GetObject(0x80000001) + Terminate (0x900D):");
    match session.raw_cmd(0x900C, &[]) {
        Ok(rc) => {
            println!("  0x900C: RC=0x{rc:04X}");
            for handle in [0x8000_0001u32, 0x0000_0000, 0x0000_0001] {
                if let Ok((grc, data)) = session.raw_read(0x1009, &[handle]) {
                    let has_soi = data.windows(2).take(512).position(|w| w[0] == 0xFF && w[1] == 0xD8);
                    println!(
                        "    after 0x900C GetObject(0x{handle:08X}): RC=0x{grc:04X} ({} byte) JPEG_SOI={:?}",
                        data.len(),
                        has_soi
                    );
                }
            }
            let _ = session.raw_cmd(0x900D, &[]);
        }
        Err(e) => println!("  0x900C: ERR {e}"),
    }

    Ok(())
}

fn cmd_test_stream() -> Result<()> {
    let session = open_first_usb_camera()?;
    let info = session.device_info().clone();
    println!(
        "=== Native USB Stream Start Probe: {} {} (FW {}) ===",
        info.manufacturer, info.model, info.device_version
    );

    println!("\n[1] Test Terminate(0x1018, 0) + wait 200ms + Open(0x101C, [0,0]) + wait 100ms:");
    println!("  0x1018(0): {:?}", session.raw_cmd(0x1018, &[0]));
    println!("  0x1018(0xFFFFFFFF): {:?}", session.raw_cmd(0x1018, &[0xFFFF_FFFF]));
    std::thread::sleep(Duration::from_millis(200));
    println!("  0xD174=1: {:?}", session.set_property_value(0xD174, &fujicam_ptp::PtpPropertyValue::UInt16(1)));
    println!("  0x101C([0,0]): {:?}", session.raw_cmd(0x101C, &[0, 0]));
    std::thread::sleep(Duration::from_millis(120));

    println!("\n[2] Poll GetObject(0x80000001) per 6 frame + test 0x1018/0x101C con 120ms settle:");
    for i in 0..4 {
        let _ = session.raw_cmd(0x1018, &[0]);
        std::thread::sleep(Duration::from_millis(30));
        let open_rc = session.raw_cmd(0x101C, &[0, 0]);
        std::thread::sleep(Duration::from_millis(60));
        if let Ok((rc, data)) = session.raw_read(0x1009, &[0x8000_0001]) {
            let sum: u64 = data.iter().fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
            let mut dec = JpegDecoder::new(&data);
            let dims = dec.decode_headers().ok().and_then(|_| dec.info()).map(|inf| format!("{}x{}", inf.width, inf.height)).unwrap_or_else(|| "?".into());
            println!("  #{i} open={open_rc:X?} get=0x{rc:04X} len={} dims={dims} hash={sum:016X}", data.len());
        }
    }

    println!("\n[3] Test InitiateCapture (0x100E, [0, 0]) -> GetObject(0x80000001) x3:");
    for i in 0..3 {
        let cap_rc = session.raw_cmd(0x100E, &[0, 0]);
        std::thread::sleep(Duration::from_millis(80));
        if let Ok((rc, data)) = session.raw_read(0x1009, &[0x8000_0001]) {
            let sum: u64 = data.iter().fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
            let mut dec = JpegDecoder::new(&data);
            let dims = dec.decode_headers().ok().and_then(|_| dec.info()).map(|inf| format!("{}x{}", inf.width, inf.height)).unwrap_or_else(|| "?".into());
            println!("  cap#{i} 0x100E={cap_rc:X?} get=0x{rc:04X} len={} dims={dims} hash={sum:016X}", data.len());
        }
    }

    Ok(())
}

fn cmd_test_focus() -> Result<()> {
    let session = open_first_usb_camera()?;
    let info = session.device_info().clone();
    println!(
        "=== Focus PTP Probe (read-only): {} {} (FW {}) ===",
        info.manufacturer, info.model, info.device_version
    );

    let candidates: &[(u16, &str)] = &[
        (0x500A, "FocusMode (std)"),
        (0xD1B8, "FujiFocusArea / Prop"),
        (0xD201, "FujiReleaseMode / DriveMode"),
        (0xD208, "FujiReleaseGesture (AF/S1)"),
        (0xD209, "FujiAFStatusCode"),
        (0xD21B, "FujiFocus / ExtendedProp"),
        (0xD21C, "FujiLiveViewStatus"),
        (0xD230, "FujiForceMode"),
    ];

    for &(code, label) in candidates {
        let desc = session.raw_read(0x1014, &[code as u32]);
        let val = session.raw_read(0x1015, &[code as u32]);
        match (desc, val) {
            (Ok((drc, dbuf)), Ok((vrc, vbuf))) => {
                let hex: String = vbuf
                    .iter()
                    .take(12)
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                println!(
                    "  0x{code:04X} ({label:<28}): desc=0x{drc:04X} ({}B), val=0x{vrc:04X} ({}B) [{hex}]",
                    dbuf.len(),
                    vbuf.len()
                );
            }
            (Err(e), _) | (_, Err(e)) => {
                println!("  0x{code:04X} ({label:<28}): ERR {e}");
            }
        }
    }

    Ok(())
}

fn cmd_bench_modes() -> Result<()> {
    let session = open_first_usb_camera()?;
    let info = session.device_info().clone();
    println!(
        "=== FPS Mode Benchmark: {} {} (FW {}) ===",
        info.manufacturer, info.model, info.device_version
    );

    session.start_liveview_stream()?;
    let mut buf = Vec::with_capacity(256 * 1024);

    for (size_val, size_label) in [(1u16, "1024x768"), (2u16, "640x480")] {
        for qual_val in [1u16, 3u16] {
            let _ = session.set_property_value(0xD174, &fujicam_ptp::PtpPropertyValue::UInt16(size_val));
            let _ = session.set_property_value(0xD173, &fujicam_ptp::PtpPropertyValue::UInt16(qual_val));
            std::thread::sleep(Duration::from_millis(80));
            // Warmup frame
            let _ = session.capture_liveview_jpeg(&mut buf);

            let start = Instant::now();
            let deadline = Duration::from_secs(2);
            let mut frames = 0u64;
            let mut unique_hashes = std::collections::HashSet::new();
            let mut total_bytes = 0usize;
            let mut dims = (0u32, 0u32);
            let mut ok = true;

            while start.elapsed() < deadline {
                match session.capture_liveview_jpeg(&mut buf) {
                    Ok(()) => {
                        let h = buf.iter().fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
                        unique_hashes.insert(h);
                        total_bytes += buf.len();
                        let mut dec = JpegDecoder::new(&buf);
                        if dec.decode_headers().is_ok() {
                            if let Some(inf) = dec.info() {
                                dims = (inf.width as u32, inf.height as u32);
                            }
                        }
                        frames += 1;
                    }
                    Err(e) => {
                        println!("  0xD174={size_val} ({size_label}) 0xD173={qual_val}: ERR {e}");
                        ok = false;
                        break;
                    }
                }
            }

            if ok {
                let secs = start.elapsed().as_secs_f64().max(0.001);
                let fps = frames as f64 / secs;
                let avg_kb = if frames > 0 { (total_bytes as f64 / frames as f64) / 1024.0 } else { 0.0 };
                println!(
                    "  0xD174={size_val} ({:<8}) 0xD173={qual_val}: {:>4.1} FPS | {}x{} | avg {:>5.1} KB | unici {}/{}",
                    size_label,
                    fps,
                    dims.0,
                    dims.1,
                    avg_kb,
                    unique_hashes.len(),
                    frames
                );
            }
        }
    }

    // Restore 1024x768 quality 1
    let _ = session.set_property_value(0xD174, &fujicam_ptp::PtpPropertyValue::UInt16(1));
    let _ = session.set_property_value(0xD173, &fujicam_ptp::PtpPropertyValue::UInt16(1));
    Ok(())
}

fn cmd_recipes(export: Option<PathBuf>) -> Result<()> {
    let recipes: Vec<FujiCustomRecipe> = builtin_xt30_recipes();
    if let Some(path) = export {
        let json = serde_json::to_string_pretty(&recipes)?;
        std::fs::write(&path, json)?;
        println!(
            "Esportate {} ricette X-Trans IV in {}",
            recipes.len(),
            path.display()
        );
    } else {
        for r in &recipes {
            println!(
                "[C{}] {:<18} | {:?} | {:?} | WB {}K (R:{:+} B:{:+})",
                r.slot,
                r.name,
                r.film_simulation,
                r.dynamic_range,
                r.white_balance.kelvin,
                r.white_balance.shift_red,
                r.white_balance.shift_blue
            );
        }
    }
    Ok(())
}
