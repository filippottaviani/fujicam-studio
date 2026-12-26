import { memo, useState } from "react";
import type { LutPresetInfo, RenderSettings, StudioPreset } from "../types/studio";
import { SliderControl } from "./SliderControl";

interface ColorLutPanelProps {
  settings: RenderSettings;
  luts: LutPresetInfo[];
  presets: StudioPreset[];
  onChange: (next: RenderSettings) => void;
}

export const ColorLutPanel = memo(function ColorLutPanel({
  settings,
  luts,
  presets,
  onChange,
}: ColorLutPanelProps) {
  const [customCubePath, setCustomCubePath] = useState("");
  const activeLutInfo = luts.find((l) => l.id === settings.lut_id);

  return (
    <>
      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Preset Rapidi Studio</h2>
          <span className="field-value">{presets.length} look</span>
        </div>
        <div className="preset-grid">
          {presets.map((p) => {
            const isActive =
              settings.lut_id === p.settings.lut_id &&
              Math.abs(settings.contrast - p.settings.contrast) < 0.01;
            return (
              <button
                key={p.id}
                type="button"
                className={`btn btn-sm preset-btn ${isActive ? "btn-primary" : ""}`}
                onClick={() =>
                  onChange({
                    ...p.settings,
                    output_width: settings.output_width,
                    output_height: settings.output_height,
                    zoom: settings.zoom,
                    pan_x: settings.pan_x,
                    pan_y: settings.pan_y,
                  })
                }
              >
                {p.name}
              </button>
            );
          })}
        </div>
      </article>

      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Simulazioni & 3D LUT (.cube)</h2>
          <span className="field-value">TRILINEAR GPU</span>
        </div>

        <div className="field-group">
          <label htmlFor="lut-select">Profilo LUT 3D Hardware</label>
          <select
            id="lut-select"
            className="select-input"
            value={luts.some((l) => l.id === settings.lut_id) ? settings.lut_id : "__custom__"}
            onChange={(e) => {
              if (e.target.value !== "__custom__") {
                onChange({ ...settings, lut_id: e.target.value });
              }
            }}
          >
            {luts.map((lut) => (
              <option key={lut.id} value={lut.id}>
                {lut.name} [{lut.category}]
              </option>
            ))}
            {!luts.some((l) => l.id === settings.lut_id) && (
              <option value="__custom__">File .cube: {settings.lut_id}</option>
            )}
          </select>
          {activeLutInfo && <p className="inline-note">{activeLutInfo.description}</p>}
        </div>

        <div className="field-group">
          <label htmlFor="custom-cube-input">Carica file .cube da disco</label>
          <div style={{ display: "flex", gap: "0.4rem" }}>
            <input
              id="custom-cube-input"
              type="text"
              className="text-input"
              placeholder="C:\LUTs\Fuji_Kodak2383.cube"
              value={customCubePath}
              onChange={(e) => setCustomCubePath(e.target.value)}
            />
            <button
              type="button"
              className="btn btn-sm"
              disabled={!customCubePath.trim()}
              onClick={() => onChange({ ...settings, lut_id: customCubePath.trim() })}
            >
              Applica
            </button>
          </div>
        </div>

        <SliderControl
          id="lut-mix-slider"
          label="Intensità LUT (Mix)"
          value={settings.lut_strength}
          min={0.0}
          max={1.0}
          step={0.02}
          defaultValue={0.85}
          formatValue={(v) => `${Math.round(v * 100)}%`}
          onChange={(lut_strength) => onChange({ ...settings, lut_strength })}
        />
      </article>

      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Tono & Bilanciamento Bianco</h2>
          <button
            type="button"
            className="reset-mini-btn"
            onClick={() =>
              onChange({
                ...settings,
                exposure_ev: 0.0,
                wb_temp: 0.0,
                wb_tint: 0.0,
                contrast: 1.0,
                highlights: 0.0,
                shadows: 0.0,
                saturation: 1.0,
                vignette: 0.0,
              })
            }
          >
            Reset Color
          </button>
        </div>

        <div className="sliders-bento-grid two-col">
          <SliderControl
            id="exposure-slider"
            label="Esposizione"
            value={settings.exposure_ev}
            min={-2.0}
            max={2.0}
            step={0.05}
            defaultValue={0.0}
            formatValue={(v) => `${v >= 0 ? "+" : ""}${v.toFixed(2)} EV`}
            onChange={(exposure_ev) => onChange({ ...settings, exposure_ev })}
          />
          <SliderControl
            id="contrast-slider"
            label="Contrasto"
            value={settings.contrast}
            min={0.6}
            max={1.6}
            step={0.02}
            defaultValue={1.0}
            onChange={(contrast) => onChange({ ...settings, contrast })}
          />
          <SliderControl
            id="wb-temp-slider"
            label="WB Temp"
            value={settings.wb_temp}
            min={-1.0}
            max={1.0}
            step={0.02}
            defaultValue={0.0}
            onChange={(wb_temp) => onChange({ ...settings, wb_temp })}
          />
          <SliderControl
            id="wb-tint-slider"
            label="WB Tinta"
            value={settings.wb_tint}
            min={-1.0}
            max={1.0}
            step={0.02}
            defaultValue={0.0}
            onChange={(wb_tint) => onChange({ ...settings, wb_tint })}
          />
          <SliderControl
            id="highlights-slider"
            label="Alte Luci"
            value={settings.highlights}
            min={-1.0}
            max={1.0}
            step={0.02}
            defaultValue={0.0}
            onChange={(highlights) => onChange({ ...settings, highlights })}
          />
          <SliderControl
            id="shadows-slider"
            label="Ombre"
            value={settings.shadows}
            min={-1.0}
            max={1.0}
            step={0.02}
            defaultValue={0.0}
            onChange={(shadows) => onChange({ ...settings, shadows })}
          />
          <SliderControl
            id="saturation-slider"
            label="Saturazione"
            value={settings.saturation}
            min={0.0}
            max={1.8}
            step={0.02}
            defaultValue={1.0}
            onChange={(saturation) => onChange({ ...settings, saturation })}
          />
          <SliderControl
            id="vignette-slider"
            label="Vignettatura"
            value={settings.vignette}
            min={0.0}
            max={1.0}
            step={0.02}
            defaultValue={0.0}
            onChange={(vignette) => onChange({ ...settings, vignette })}
          />
        </div>
      </article>
    </>
  );
});
