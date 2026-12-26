import { useEffect, useMemo, useRef, useState } from "react";
import {
  fetchLatestPreviewFrame,
  getMediaOutputDir,
  isTauriRuntime,
  openMediaOutputDir,
  setVideoRecording,
  takePhotoSnapshot,
} from "../lib/bridge";
import type { LutPresetInfo, RenderSettings, StudioTelemetry } from "../types/studio";

interface ViewfinderProps {
  settings: RenderSettings;
  telemetry: StudioTelemetry;
  luts: LutPresetInfo[];
  onChangeSettings: (next: RenderSettings) => void;
}

const QUICK_LUT_IDS = ["none", "reala_ace", "classic_neg", "eterna_cinema"];

export function Viewfinder({
  settings,
  telemetry,
  luts,
  onChangeSettings,
}: ViewfinderProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const dragRef = useRef<{ active: boolean; x: number; y: number }>({
    active: false,
    x: 0,
    y: 0,
  });
  const [showGrid, setShowGrid] = useState(true);
  const [focusLoupe, setFocusLoupe] = useState(false);
  const [loupeOrigin, setLoupeOrigin] = useState<{ x: number; y: number }>({
    x: 50,
    y: 50,
  });
  const [timerSecs, setTimerSecs] = useState<0 | 3 | 10>(0);
  const [countdown, setCountdown] = useState<number | null>(null);
  const [countdownAction, setCountdownAction] = useState<"photo" | "record" | null>(null);
  const [captureFeedback, setCaptureFeedback] = useState<{
    kind: "ok" | "rec" | "error";
    text: string;
  } | null>(null);
  const [mediaDir, setMediaDir] = useState<string>("Immagini\\FujiCam Studio");
  const [shutterFlash, setShutterFlash] = useState(false);
  const countdownTimerRef = useRef<number | null>(null);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;

  useEffect(() => {
    void getMediaOutputDir().then(setMediaDir);
  }, []);

  const fileNameOnly = (fullPath: string) => {
    const parts = fullPath.split(/[\\/]/);
    return parts[parts.length - 1] || fullPath;
  };

  const clearCountdown = () => {
    if (countdownTimerRef.current !== null) {
      window.clearInterval(countdownTimerRef.current);
      countdownTimerRef.current = null;
    }
    setCountdown(null);
    setCountdownAction(null);
  };

  useEffect(() => {
    return () => {
      if (countdownTimerRef.current !== null) {
        window.clearInterval(countdownTimerRef.current);
      }
    };
  }, []);

  const executePhoto = async () => {
    setShutterFlash(true);
    window.setTimeout(() => setShutterFlash(false), 180);
    try {
      const saved = await takePhotoSnapshot();
      setCaptureFeedback({
        kind: "ok",
        text: `Foto salvata: ${fileNameOnly(saved)}`,
      });
    } catch (err) {
      setCaptureFeedback({
        kind: "error",
        text: `Errore scatto: ${String(err)}`,
      });
    }
  };

  const executeToggleRecord = async () => {
    try {
      const nextStart = !telemetry.recording;
      const msg = await setVideoRecording(nextStart);
      setCaptureFeedback(
        nextStart
          ? { kind: "rec", text: `Registrazione avviata: ${fileNameOnly(msg)}` }
          : { kind: "ok", text: `Video salvato: ${fileNameOnly(msg)}` }
      );
    } catch (err) {
      setCaptureFeedback({
        kind: "error",
        text: `Errore REC: ${String(err)}`,
      });
    }
  };

  const startWithTimer = (action: "photo" | "record") => {
    if (countdown !== null) {
      clearCountdown();
      return;
    }
    if (action === "record" && telemetry.recording) {
      void executeToggleRecord();
      return;
    }
    if (timerSecs === 0) {
      if (action === "photo") void executePhoto();
      else void executeToggleRecord();
      return;
    }
    let remaining = timerSecs;
    setCountdownAction(action);
    setCountdown(remaining);
    countdownTimerRef.current = window.setInterval(() => {
      remaining -= 1;
      if (remaining <= 0) {
        clearCountdown();
        if (action === "photo") void executePhoto();
        else void executeToggleRecord();
      } else {
        setCountdown(remaining);
      }
    }, 1000);
  };

  const formatElapsed = (secs: number) => {
    const total = Math.max(0, Math.floor(secs));
    const m = String(Math.floor(total / 60)).padStart(2, "0");
    const s = String(total % 60).padStart(2, "0");
    return `${m}:${s}`;
  };

  useEffect(() => {
    let cancelled = false;
    let lastSeq = -1;
    let webTick = 0;

    async function pollLoop() {
      while (!cancelled) {
        const canvas = canvasRef.current;
        if (canvas && isTauriRuntime()) {
          try {
            const buf = await fetchLatestPreviewFrame();
            if (buf && buf.byteLength > 16) {
              const header = new Uint32Array(buf, 0, 4);
              const w = header[0];
              const h = header[1];
              const seq = header[2];
              if (w > 0 && h > 0 && seq !== lastSeq && buf.byteLength >= 16 + w * h * 4) {
                lastSeq = seq;
                if (canvas.width !== w || canvas.height !== h) {
                  canvas.width = w;
                  canvas.height = h;
                }
                const ctx = canvas.getContext("2d", { alpha: false });
                if (ctx) {
                  const pixels = new Uint8ClampedArray(buf, 16, w * h * 4);
                  ctx.putImageData(new ImageData(pixels, w, h), 0, 0);
                }
              }
            }
          } catch {
            // Transient IPC frame skip
          }
          await new Promise((r) => setTimeout(r, 38));
        } else if (canvas) {
          drawWebCalibrationFallback(canvas, settingsRef.current, webTick++);
          await new Promise((r) => setTimeout(r, 33));
        } else {
          await new Promise((r) => setTimeout(r, 50));
        }
      }
    }

    void pollLoop();
    return () => {
      cancelled = true;
    };
  }, []);

  const hist = telemetry.histogram;
  const histPolylines = useMemo(() => {
    const maxHist = Math.max(1, ...hist.luma, ...hist.red, ...hist.green, ...hist.blue);
    const toPolyline = (bins: number[]) =>
      bins
        .map((v, i) => {
          const x = (i / Math.max(1, bins.length - 1)) * 200;
          const y = 40 - (v / maxHist) * 36;
          return `${x.toFixed(1)},${y.toFixed(1)}`;
        })
        .join(" ");
    return {
      red: `0,40 ${toPolyline(hist.red)} 200,40`,
      green: `0,40 ${toPolyline(hist.green)} 200,40`,
      blue: `0,40 ${toPolyline(hist.blue)} 200,40`,
      luma: `0,40 ${toPolyline(hist.luma)} 200,40`,
    };
  }, [hist]);

  const quickLuts = QUICK_LUT_IDS.map((id) => luts.find((l) => l.id === id)).filter(
    (item): item is LutPresetInfo => Boolean(item)
  );

  const isSensorLive =
    telemetry.connection_mode === "webcam_or_tether" ||
    telemetry.connection_mode === "wireless_ptp_ip";

  return (
    <section className="stage-column" aria-label="Mirino e telemetria live">
      {telemetry.guidance_banner ? (
        <div className="guidance-banner" role="status">
          <span>{telemetry.guidance_banner}</span>
        </div>
      ) : (
        <div aria-hidden="true" />
      )}

      {/* Hero Bento Tile: Live 16:9 Viewfinder */}
      <article className="bento-tile viewfinder-tile">
        <div
          className={`viewfinder-viewport ${focusLoupe ? "loupe-active" : ""}`}
          tabIndex={0}
          role="region"
          aria-label="Anteprima video 16:9. Trascina per spostare l'inquadratura, usa la rotellina per lo zoom. Premi F per Focus Check 2.5×, P per Peaking."
          onPointerDown={(e) => {
            if (focusLoupe) {
              const rect = e.currentTarget.getBoundingClientRect();
              const x = Math.max(0, Math.min(100, ((e.clientX - rect.left) / rect.width) * 100));
              const y = Math.max(0, Math.min(100, ((e.clientY - rect.top) / rect.height) * 100));
              setLoupeOrigin({ x, y });
              e.currentTarget.setPointerCapture(e.pointerId);
              dragRef.current = { active: true, x: e.clientX, y: e.clientY };
              return;
            }
            e.currentTarget.setPointerCapture(e.pointerId);
            dragRef.current = { active: true, x: e.clientX, y: e.clientY };
          }}
          onPointerMove={(e) => {
            if (!dragRef.current.active) return;
            if (focusLoupe) {
              const rect = e.currentTarget.getBoundingClientRect();
              const x = Math.max(0, Math.min(100, ((e.clientX - rect.left) / rect.width) * 100));
              const y = Math.max(0, Math.min(100, ((e.clientY - rect.top) / rect.height) * 100));
              setLoupeOrigin({ x, y });
              return;
            }
            const dx = (e.clientX - dragRef.current.x) / 280;
            const dy = (e.clientY - dragRef.current.y) / 200;
            dragRef.current = { active: true, x: e.clientX, y: e.clientY };
            onChangeSettings({
              ...settings,
              pan_x: Math.max(-1, Math.min(1, settings.pan_x + dx)),
              pan_y: Math.max(-1, Math.min(1, settings.pan_y + dy)),
            });
          }}
          onPointerUp={() => {
            dragRef.current.active = false;
          }}
          onWheel={(e) => {
            const delta = e.deltaY < 0 ? 0.08 : -0.08;
            onChangeSettings({
              ...settings,
              zoom: Math.max(1.0, Math.min(3.0, Number((settings.zoom + delta).toFixed(2)))),
            });
          }}
          onKeyDown={(e) => {
            if (e.key === "f" || e.key === "F") {
              setFocusLoupe((prev) => !prev);
              return;
            }
            if (e.key === "p" || e.key === "P") {
              onChangeSettings({
                ...settings,
                show_focus_peaking: !settings.show_focus_peaking,
              });
              return;
            }
            if (e.key === "Escape" && focusLoupe) {
              setFocusLoupe(false);
              return;
            }
            const step = 0.05;
            if (e.key === "ArrowLeft")
              onChangeSettings({ ...settings, pan_x: Math.max(-1, settings.pan_x - step) });
            if (e.key === "ArrowRight")
              onChangeSettings({ ...settings, pan_x: Math.min(1, settings.pan_x + step) });
            if (e.key === "ArrowUp")
              onChangeSettings({ ...settings, pan_y: Math.max(-1, settings.pan_y - step) });
            if (e.key === "ArrowDown")
              onChangeSettings({ ...settings, pan_y: Math.min(1, settings.pan_y + step) });
          }}
        >
          <canvas
            ref={canvasRef}
            width={960}
            height={540}
            className="viewfinder-canvas"
            style={
              focusLoupe
                ? {
                    transform: "scale(2.5)",
                    transformOrigin: `${loupeOrigin.x.toFixed(1)}% ${loupeOrigin.y.toFixed(1)}%`,
                  }
                : undefined
            }
          />
          {showGrid && !focusLoupe && <div className="grid-overlay" aria-hidden="true" />}
          {focusLoupe && <div className="loupe-crosshair" aria-hidden="true" />}
          {shutterFlash && <div className="shutter-flash" aria-hidden="true" />}
          {countdown !== null && (
            <div className="countdown-overlay" aria-live="assertive">
              <span>{countdown}</span>
              <small>{countdownAction === "record" ? "AVVIO REC" : "SCATTO FOTO"}</small>
            </div>
          )}

          <span className="reticle-corner reticle-tl" aria-hidden="true" />
          <span className="reticle-corner reticle-tr" aria-hidden="true" />
          <span className="reticle-corner reticle-bl" aria-hidden="true" />
          <span className="reticle-corner reticle-br" aria-hidden="true" />

          <div className="viewfinder-overlay-top" aria-hidden="true">
            <span className={`overlay-pill ${telemetry.recording ? "rec" : isSensorLive ? "live" : ""}`}>
              {telemetry.recording
                ? `● REC ${formatElapsed(telemetry.recording_elapsed_secs)}`
                : telemetry.connection_state}
            </span>
            <span className={`overlay-pill ${focusLoupe ? "loupe" : ""}`}>
              {focusLoupe
                ? "FOCUS CHECK 2.5× · SOLO MIRINO"
                : `${settings.zoom.toFixed(2)}× · ${settings.aspect_mode === "fill16x9" ? "16:9" : "4:3"}`}
            </span>
          </div>
        </div>

        {/* Unobstructed Capture & Status Bar directly below the image */}
        <div className="capture-dock" role="toolbar" aria-label="Scatto foto e registrazione video">
          <div className="capture-actions">
            <button
              type="button"
              className="btn btn-sm capture-btn btn-primary"
              onClick={() => startWithTimer("photo")}
              title={`Salva snapshot PNG 1080p con LUT in ${mediaDir}`}
            >
              {countdown !== null && countdownAction === "photo"
                ? `Annulla (${countdown}s)`
                : "Scatta Foto"}
            </button>
            <button
              type="button"
              className={`btn btn-sm capture-btn ${telemetry.recording ? "rec-active" : ""}`}
              onClick={() => startWithTimer("record")}
              title={`Registra video AVI MJPEG 1080p con LUT in ${mediaDir}`}
            >
              {telemetry.recording
                ? `■ Stop (${formatElapsed(telemetry.recording_elapsed_secs)})`
                : countdown !== null && countdownAction === "record"
                  ? `Annulla (${countdown}s)`
                  : "● Registra"}
            </button>
            <div className="timer-pills" role="group" aria-label="Timer autoscatto">
              {([0, 3, 10] as const).map((t) => (
                <button
                  key={t}
                  type="button"
                  className="chip-toggle"
                  aria-pressed={timerSecs === t}
                  onClick={() => setTimerSecs(t)}
                >
                  {t === 0 ? "0s" : `${t}s`}
                </button>
              ))}
            </div>
          </div>

          <div className="capture-meta">
            {captureFeedback ? (
              <span className={`capture-badge ${captureFeedback.kind}`} role="status" aria-live="polite">
                {captureFeedback.kind === "ok"
                  ? "✓ "
                  : captureFeedback.kind === "rec"
                    ? "● "
                    : "⚠ "}
                {captureFeedback.text}
              </span>
            ) : (
              <span className="capture-path" title={mediaDir}>
                {mediaDir}
              </span>
            )}
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void openMediaOutputDir()}
              title={`Apri cartella: ${mediaDir}`}
            >
              Apri
            </button>
          </div>
        </div>
      </article>

      {/* Compact Essential Bottom Strip: Histogram + HUD/Quick LUTs */}
      <div className="dock-bento compact">
        <article className="bento-tile dock-tile">
          <div className="tile-header">
            <h2 className="tile-title">Histogram</h2>
            <span className="field-value tabular">
              GPU {telemetry.gpu_ms.toFixed(1)}ms · DEC {telemetry.decode_ms.toFixed(1)}ms
            </span>
          </div>
          <svg
            className="histogram-svg"
            viewBox="0 0 200 40"
            preserveAspectRatio="none"
            role="img"
            aria-label="Istogramma RGB e luminanza in tempo reale"
          >
            <polyline
              fill="rgba(226, 90, 43, 0.14)"
              stroke="rgba(242, 108, 86, 0.72)"
              strokeWidth="1"
              points={histPolylines.red}
            />
            <polyline
              fill="rgba(47, 179, 124, 0.12)"
              stroke="rgba(78, 206, 150, 0.7)"
              strokeWidth="1"
              points={histPolylines.green}
            />
            <polyline
              fill="rgba(88, 148, 232, 0.12)"
              stroke="rgba(110, 168, 245, 0.7)"
              strokeWidth="1"
              points={histPolylines.blue}
            />
            <polyline
              fill="rgba(238, 240, 244, 0.14)"
              stroke="#eef0f4"
              strokeWidth="1.2"
              points={histPolylines.luma}
            />
          </svg>
        </article>

        <article className="bento-tile dock-tile">
          <div className="tile-header">
            <h2 className="tile-title">HUD & Quick Looks</h2>
          </div>
          <div className="quick-chip-grid" role="group" aria-label="Overlay mirino">
            <button
              type="button"
              className="chip-toggle"
              aria-pressed={showGrid}
              onClick={() => setShowGrid((g) => !g)}
            >
              GRID 3×3
            </button>
            <button
              type="button"
              className="chip-toggle"
              aria-pressed={settings.show_focus_peaking}
              onClick={() =>
                onChangeSettings({
                  ...settings,
                  show_focus_peaking: !settings.show_focus_peaking,
                })
              }
            >
              PEAKING
            </button>
            <button
              type="button"
              className="chip-toggle"
              aria-pressed={focusLoupe}
              title="Zoom di controllo fuoco 2.5× solo nel mirino (tasto F)"
              onClick={() => setFocusLoupe((prev) => !prev)}
            >
              LOUPE 2.5×
            </button>
            <button
              type="button"
              className="chip-toggle"
              aria-pressed={settings.show_zebras}
              onClick={() =>
                onChangeSettings({ ...settings, show_zebras: !settings.show_zebras })
              }
            >
              ZEBRA 95%
            </button>
          </div>
          <div className="quick-chip-grid" role="group" aria-label="LUT rapide">
            {quickLuts.map((lut) => (
              <button
                key={lut.id}
                type="button"
                className="chip-toggle"
                aria-pressed={settings.lut_id === lut.id}
                onClick={() => onChangeSettings({ ...settings, lut_id: lut.id })}
              >
                {lut.id === "none" ? "Neutral" : lut.name.split(" ")[0] + " " + (lut.name.split(" ")[1] ?? "")}
              </button>
            ))}
          </div>
        </article>
      </div>
    </section>
  );
}

function drawWebCalibrationFallback(
  canvas: HTMLCanvasElement,
  s: RenderSettings,
  tick: number
) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  const swatches = [
    "#c29682",
    "#735244",
    "#5e7a9c",
    "#576c43",
    "#c15a63",
    "#e7c71f",
    "#383d96",
    "#f0f0ec",
  ];
  const exp = Math.pow(2, s.exposure_ev * 0.45);
  ctx.save();
  ctx.fillStyle = "#0b0c0e";
  ctx.fillRect(0, 0, w, h);
  ctx.filter = `brightness(${exp}) contrast(${s.contrast}) saturate(${
    s.lut_id === "acros_punch" ? 0 : s.saturation
  })`;
  ctx.translate(w / 2 + s.pan_x * 110, h / 2 + s.pan_y * 75);
  ctx.scale((s.mirror_horizontal ? -1 : 1) * s.zoom, (s.flip_vertical ? -1 : 1) * s.zoom);
  ctx.translate(-w / 2, -h / 2);

  swatches.forEach((col, idx) => {
    ctx.fillStyle = col;
    ctx.fillRect((idx * w) / swatches.length, 0, w / swatches.length + 1, h * 0.56);
  });
  const grad = ctx.createLinearGradient(0, 0, w, 0);
  grad.addColorStop(0, "#050505");
  grad.addColorStop(1, "#fafafa");
  ctx.fillStyle = grad;
  ctx.fillRect(0, h * 0.56, w, h * 0.2);

  ctx.fillStyle = "#1c1f24";
  ctx.fillRect(0, h * 0.76, w, h * 0.24);
  ctx.fillStyle = "#e25a2b";
  ctx.fillRect((tick * 6) % w, h * 0.82, 72, 16);
  ctx.restore();
}
