import { memo, useState } from "react";
import {
  connectHybridWifi,
  fetchCameraProbeReport,
  refreshHardwareDevices,
  selectSource,
  triggerRemoteAutofocus,
} from "../lib/bridge";
import type {
  CameraProbeReport,
  DiscoveredCamera,
  FujiCustomRecipe,
  SourceSelection,
  UvcDeviceInfo,
} from "../types/studio";

interface CameraRecipesPanelProps {
  activeSource: SourceSelection;
  usbCameras: DiscoveredCamera[];
  uvcDevices: UvcDeviceInfo[];
  recipes: FujiCustomRecipe[];
  onDevicesUpdated: (usb: DiscoveredCamera[], uvc: UvcDeviceInfo[]) => void;
}

export const CameraRecipesPanel = memo(function CameraRecipesPanel({
  activeSource,
  usbCameras,
  uvcDevices,
  recipes,
  onDevicesUpdated,
}: CameraRecipesPanelProps) {
  const [probe, setProbe] = useState<CameraProbeReport | null>(null);
  const [wifiIp, setWifiIp] = useState("192.168.0.1");
  const [wifiStatus, setWifiStatus] = useState<string | null>(null);
  const [afStatus, setAfStatus] = useState<string | null>(null);

  const handleRefresh = async () => {
    const [usb, uvc] = await refreshHardwareDevices();
    onDevicesUpdated(usb, uvc);
    const rep = await fetchCameraProbeReport();
    if (rep) setProbe(rep);
  };

  const handleConnectWifi = async () => {
    const target = wifiIp.trim() || "192.168.0.1";
    setWifiStatus(`Connessione a ${target}:55740...`);
    try {
      const rep = await connectHybridWifi(target);
      setProbe(rep);
      setWifiStatus(`Connesso via Wi-Fi a ${rep.device_info.model} (${rep.properties.length} prop)`);
    } catch (err) {
      setWifiStatus(`Wi-Fi non raggiungibile: ${String(err)}`);
    }
  };

  const handleTriggerAf = async () => {
    setAfStatus("Invio mezzo scatto AF-S (0xD208)...");
    try {
      await triggerRemoteAutofocus();
      setAfStatus("AF-S eseguito.");
    } catch (err) {
      setAfStatus(String(err));
    }
  };

  return (
    <>
      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Sorgente Acquisizione</h2>
          <button type="button" className="btn btn-sm" onClick={handleRefresh}>
            Scansiona Bus
          </button>
        </div>

        <div className="segmented-row">
          <button
            type="button"
            className={`btn btn-sm ${activeSource.kind === "auto_usb" ? "btn-primary" : ""}`}
            aria-pressed={activeSource.kind === "auto_usb"}
            onClick={() => void selectSource({ kind: "auto_usb" })}
          >
            Auto USB-C
          </button>
          <button
            type="button"
            className={`btn btn-sm ${activeSource.kind === "wifi_ptpip" ? "btn-primary" : ""}`}
            aria-pressed={activeSource.kind === "wifi_ptpip"}
            onClick={() =>
              void selectSource({ kind: "wifi_ptpip", ip: wifiIp.trim() || "192.168.0.1" })
            }
          >
            Wi-Fi PTP/IP
          </button>
          <button
            type="button"
            className={`btn btn-sm ${activeSource.kind === "test_pattern" ? "btn-primary" : ""}`}
            aria-pressed={activeSource.kind === "test_pattern"}
            onClick={() => void selectSource({ kind: "test_pattern" })}
          >
            Chart 4:3
          </button>
          <button
            type="button"
            className={`btn btn-sm ${activeSource.kind === "mock_xt30" ? "btn-primary" : ""}`}
            aria-pressed={activeSource.kind === "mock_xt30"}
            onClick={() => void selectSource({ kind: "mock_xt30" })}
          >
            Mock X-T30
          </button>
        </div>

        {usbCameras.length > 0 && (
          <div className="recipe-item">
            <strong>Fotocamere USB WPD ({usbCameras.length})</strong>
            {usbCameras.map((c) => (
              <span key={c.device_id} className="recipe-meta">
                {c.model_hint} · 0x{c.vendor_id.toString(16)}:0x{c.product_id.toString(16)}
              </span>
            ))}
          </div>
        )}

        {uvcDevices.length > 0 && (
          <div className="recipe-item">
            <strong>Acquisizione HDMI / UVC ({uvcDevices.length})</strong>
            <div className="segmented-row" style={{ marginBlockStart: "0.25rem" }}>
              {uvcDevices.map((u) => {
                const isSelected =
                  activeSource.kind === "uvc_capture" && activeSource.device_name === u.name;
                return (
                  <button
                    key={u.name}
                    type="button"
                    className={`btn btn-sm ${isSelected ? "btn-primary" : ""}`}
                    aria-pressed={isSelected}
                    onClick={() => void selectSource({ kind: "uvc_capture", device_name: u.name })}
                  >
                    {u.name}
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </article>

      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Wi-Fi PTP/IP & Fuoco Remoto</h2>
          <span className="field-value">:55740 / :55742</span>
        </div>
        <p className="inline-note">
          Collega il PC all&apos;hotspot della X-T30 (modalità Wireless Communication) per stream
          Live View Wi-Fi e controlli sbloccati (AF-S 0xD208, ISO, WB). Senza Ethernet perderai
          Internet durante la sessione.
        </p>
        <div style={{ display: "flex", gap: "0.5rem", alignItems: "center" }}>
          <input
            type="text"
            value={wifiIp}
            onChange={(e) => setWifiIp(e.target.value)}
            aria-label="Indirizzo IP Wi-Fi della fotocamera"
            placeholder="192.168.0.1"
            style={{
              flex: 1,
              minInlineSize: 0,
              padding: "0.35rem 0.5rem",
              borderRadius: "var(--radius-sm)",
              border: "1px solid var(--border-subtle)",
              background: "var(--bg-canvas)",
              color: "var(--text-primary)",
              fontFamily: "var(--font-mono)",
              fontSize: "12px",
            }}
          />
          <button
            type="button"
            className="btn btn-sm"
            onClick={() =>
              void selectSource({ kind: "wifi_ptpip", ip: wifiIp.trim() || "192.168.0.1" })
            }
          >
            Avvia Stream
          </button>
        </div>
        <div className="segmented-row">
          <button type="button" className="btn btn-sm" onClick={handleConnectWifi}>
            Collega Controllo Wi-Fi
          </button>
          <button type="button" className="btn btn-sm btn-primary" onClick={handleTriggerAf}>
            AF-S Remoto
          </button>
        </div>
        {wifiStatus && <span className="recipe-meta">{wifiStatus}</span>}
        {afStatus && <span className="recipe-meta">{afStatus}</span>}

        {probe && (
          <div className="recipe-item">
            <strong>
              PTP Inspector: {probe.device_info.model} ({probe.properties.length} prop)
            </strong>
            <div className="probe-list">
              {probe.properties.slice(0, 12).map((p) => (
                <span key={p.property_code} className="recipe-meta">
                  0x{p.property_code.toString(16).toUpperCase()} {p.property_name} [
                  {p.writable ? "RW" : "RO"}]
                </span>
              ))}
            </div>
          </div>
        )}
      </article>

      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Film Recipes X-Trans IV (C1–C7)</h2>
          <span className="field-value">{recipes.length} slot</span>
        </div>
        <div className="recipes-grid">
          {recipes.map((r) => (
            <div key={r.slot} className="recipe-item">
              <div className="field-header">
                <strong>
                  C{r.slot} · {r.name}
                </strong>
                <span className="evf-badge">{r.dynamic_range.toUpperCase()}</span>
              </div>
              <span className="recipe-meta">
                {r.film_simulation} · WB {r.white_balance.kelvin}K (R:
                {r.white_balance.shift_red >= 0
                  ? `+${r.white_balance.shift_red}`
                  : r.white_balance.shift_red}{" "}
                B:
                {r.white_balance.shift_blue >= 0
                  ? `+${r.white_balance.shift_blue}`
                  : r.white_balance.shift_blue}
                )
              </span>
              <span className="recipe-meta">
                H:{r.highlight_tone} S:{r.shadow_tone} Col:{r.color} Sharp:{r.sharpness} NR:
                {r.noise_reduction}
              </span>
            </div>
          ))}
        </div>
      </article>
    </>
  );
});
