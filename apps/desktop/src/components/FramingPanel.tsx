import { memo } from "react";
import type { AspectMode, RenderSettings } from "../types/studio";
import { SliderControl } from "./SliderControl";

interface FramingPanelProps {
  settings: RenderSettings;
  onChange: (next: RenderSettings) => void;
}

export const FramingPanel = memo(function FramingPanel({ settings, onChange }: FramingPanelProps) {
  const setResolution = (w: number, h: number) => {
    onChange({ ...settings, output_width: w, output_height: h });
  };

  const setAspect = (aspect_mode: AspectMode) => {
    onChange({ ...settings, aspect_mode });
  };

  return (
    <>
      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Risoluzione & Geometria 16:9</h2>
          <span className="field-value">
            {settings.output_width}×{settings.output_height}
          </span>
        </div>

        <div className="field-group">
          <span className="field-header">Risoluzione Uscita Virtual Camera</span>
          <div className="segmented-row">
            <button
              type="button"
              className={`btn btn-sm ${settings.output_width === 1920 ? "btn-primary" : ""}`}
              aria-pressed={settings.output_width === 1920}
              onClick={() => setResolution(1920, 1080)}
            >
              1920×1080 (FHD)
            </button>
            <button
              type="button"
              className={`btn btn-sm ${settings.output_width === 1280 ? "btn-primary" : ""}`}
              aria-pressed={settings.output_width === 1280}
              onClick={() => setResolution(1280, 720)}
            >
              1280×720 (HD)
            </button>
          </div>
        </div>

        <div className="field-group">
          <span className="field-header">Adattamento Sensore 4:3 → 16:9</span>
          <div className="segmented-row">
            <button
              type="button"
              className={`btn btn-sm ${settings.aspect_mode === "fill16x9" ? "btn-primary" : ""}`}
              aria-pressed={settings.aspect_mode === "fill16x9"}
              onClick={() => setAspect("fill16x9")}
            >
              16:9 Fill (Zero Bande)
            </button>
            <button
              type="button"
              className={`btn btn-sm ${settings.aspect_mode === "fit_original" ? "btn-primary" : ""}`}
              aria-pressed={settings.aspect_mode === "fit_original"}
              onClick={() => setAspect("fit_original")}
            >
              4:3 Intero
            </button>
          </div>
        </div>
      </article>

      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Ottica Digitale & Pan/Zoom</h2>
          <button
            type="button"
            className="reset-mini-btn"
            onClick={() =>
              onChange({
                ...settings,
                zoom: 1.0,
                pan_x: 0.0,
                pan_y: 0.0,
                mirror_horizontal: false,
                flip_vertical: false,
              })
            }
          >
            Reset Ottica
          </button>
        </div>

        <SliderControl
          id="zoom-slider"
          label="Zoom Digitale Catmull-Rom"
          value={settings.zoom}
          min={1.0}
          max={2.6}
          step={0.02}
          defaultValue={1.0}
          formatValue={(v) => `${v.toFixed(2)}×`}
          onChange={(zoom) => onChange({ ...settings, zoom })}
        />

        <div className="sliders-bento-grid two-col">
          <SliderControl
            id="pan-x-slider"
            label="Pan X"
            value={settings.pan_x}
            min={-1.0}
            max={1.0}
            step={0.02}
            defaultValue={0.0}
            onChange={(pan_x) => onChange({ ...settings, pan_x })}
          />

          <SliderControl
            id="pan-y-slider"
            label="Pan Y"
            value={settings.pan_y}
            min={-1.0}
            max={1.0}
            step={0.02}
            defaultValue={0.0}
            onChange={(pan_y) => onChange({ ...settings, pan_y })}
          />
        </div>

        <div className="segmented-row">
          <button
            type="button"
            className="btn btn-sm"
            aria-pressed={settings.mirror_horizontal}
            onClick={() =>
              onChange({ ...settings, mirror_horizontal: !settings.mirror_horizontal })
            }
          >
            {settings.mirror_horizontal ? "Specchia ON" : "Specchia Orizz."}
          </button>
          <button
            type="button"
            className="btn btn-sm"
            aria-pressed={settings.flip_vertical}
            onClick={() =>
              onChange({ ...settings, flip_vertical: !settings.flip_vertical })
            }
          >
            {settings.flip_vertical ? "Capovolgi ON" : "Capovolgi Vert."}
          </button>
        </div>
      </article>

      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Upscaling & Nitidezza GPU</h2>
          <span className="field-value">AMD CAS</span>
        </div>
        <SliderControl
          id="cas-slider"
          label="Contrast Adaptive Sharpening"
          value={settings.cas_sharpness}
          min={0.0}
          max={1.0}
          step={0.02}
          defaultValue={0.45}
          formatValue={(v) => `${Math.round(v * 100)}%`}
          onChange={(cas_sharpness) => onChange({ ...settings, cas_sharpness })}
        />
        <p className="inline-note">
          Recupera micro-dettaglio su occhi e texture senza introdurre aloni di sharpening.
        </p>
      </article>
    </>
  );
});
