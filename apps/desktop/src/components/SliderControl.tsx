import type { CSSProperties } from "react";

interface SliderControlProps {
  id: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  defaultValue: number;
  formatValue?: (val: number) => string;
  onChange: (next: number) => void;
}

export function SliderControl({
  id,
  label,
  value,
  min,
  max,
  step,
  defaultValue,
  formatValue,
  onChange,
}: SliderControlProps) {
  const display = formatValue ? formatValue(value) : value.toFixed(2);
  const isModified = Math.abs(value - defaultValue) > step * 0.4;

  const sliderVars = {
    "--attr-min": min,
    "--attr-max": max,
    "--control-value": value,
  } as CSSProperties;

  return (
    <div className="field-group">
      <div className="field-header">
        <label htmlFor={id}>{label}</label>
        <div style={{ display: "flex", alignItems: "center", gap: "0.35rem" }}>
          <span className="field-value">{display}</span>
          {isModified && (
            <button
              type="button"
              className="reset-mini-btn"
              onClick={() => onChange(defaultValue)}
              aria-label={`Ripristina ${label}`}
              title="Ripristina valore neutro"
            >
              ↺
            </button>
          )}
        </div>
      </div>
      <input
        id={id}
        type="range"
        className="range-slider"
        min={min}
        max={max}
        step={step}
        value={value}
        aria-valuetext={display}
        style={sliderVars}
        onChange={(e) => onChange(Number(e.target.value))}
      />
    </div>
  );
}
