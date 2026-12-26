import { memo } from "react";
import type { StudioTelemetry } from "../types/studio";

interface TopBarProps {
  telemetry: StudioTelemetry;
  vcamBusy: boolean;
  onToggleVirtualCam: () => void;
  onRegisterDriver: () => void;
}

export const TopBar = memo(function TopBar({
  telemetry,
  vcamBusy,
  onToggleVirtualCam,
  onRegisterDriver,
}: TopBarProps) {
  const isSensorLive =
    telemetry.connection_mode === "webcam_or_tether" ||
    telemetry.connection_mode === "wireless_ptp_ip";

  return (
    <header className="studio-topbar">
      <div className="brand-group">
        <span className="brand-mark" aria-hidden="true" />
        <h1 className="brand-title">FujiCam Studio</h1>
      </div>

      <div className="topbar-meta" aria-label="Stato fotocamera">
        <span className={`evf-badge ${isSensorLive ? "ok" : "warn"}`}>
          {telemetry.camera_model}
        </span>
        <span className="evf-badge tabular">
          {telemetry.input_resolution} → {telemetry.output_resolution}
        </span>
        <span className="evf-badge tabular">
          {telemetry.fps.toFixed(1)} FPS
        </span>
        {telemetry.battery_percent !== null && (
          <span
            className={`evf-badge tabular ${telemetry.battery_percent <= 20 ? "warn" : ""}`}
          >
            BAT {telemetry.battery_percent}%
          </span>
        )}
      </div>

      <div className="topbar-actions">
        {!telemetry.vcam.registered_in_os && (
          <button
            type="button"
            className="btn btn-sm"
            disabled={vcamBusy}
            onClick={onRegisterDriver}
            title="Registra fujicam_dshow.dll per OBS, Teams, Discord e Chrome"
          >
            {vcamBusy ? "Registrazione..." : "Installa VCam"}
          </button>
        )}
        <button
          type="button"
          className={`btn btn-sm ${telemetry.vcam.active_streaming ? "btn-tally-on" : ""}`}
          aria-pressed={telemetry.vcam.active_streaming}
          onClick={onToggleVirtualCam}
        >
          <span
            className={`status-dot ${telemetry.vcam.active_streaming ? "on" : ""}`}
            aria-hidden="true"
          />
          {telemetry.vcam.active_streaming ? "ON AIR" : "Standby"}
        </button>
      </div>
    </header>
  );
});
