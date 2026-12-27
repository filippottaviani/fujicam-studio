import { memo, useEffect, useState } from "react";
import {
  downloadSdObjects,
  getSdImportDir,
  listSdObjects,
  openSdImportDir,
} from "../lib/bridge";
import type { PtpObjectInfo } from "../types/studio";

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

export const SdCardPanel = memo(function SdCardPanel() {
  const [items, setItems] = useState<PtpObjectInfo[]>([]);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [destDir, setDestDir] = useState("Immagini\\FujiCam Studio\\SD Import");

  useEffect(() => {
    void getSdImportDir().then(setDestDir);
  }, []);

  const handleScan = async () => {
    setBusy(true);
    setStatus("Lettura scheda SD via PTP/WinUSB...");
    try {
      const list = await listSdObjects();
      setItems(list);
      setSelected(new Set());
      setStatus(
        list.length > 0
          ? `Trovati ${list.length} file sulla scheda SD.`
          : "Nessun file trovato sulla scheda SD."
      );
    } catch (err) {
      setStatus(String(err));
    } finally {
      setBusy(false);
    }
  };

  const toggleItem = (handle: number) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(handle)) next.delete(handle);
      else next.add(handle);
      return next;
    });
  };

  const toggleAll = () => {
    if (selected.size === items.length) {
      setSelected(new Set());
    } else {
      setSelected(new Set(items.map((i) => i.handle)));
    }
  };

  const handleDownload = async () => {
    if (selected.size === 0) return;
    setBusy(true);
    setStatus(`Download di ${selected.size} file in corso...`);
    try {
      const msg = await downloadSdObjects(Array.from(selected));
      setStatus(`✓ ${msg}`);
    } catch (err) {
      setStatus(`Errore download: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <article className="bento-tile inspector-bento-card">
        <div className="tile-header">
          <h2 className="tile-title">Download Foto (Scheda SD)</h2>
          <span className="field-value">WinUSB / PTP</span>
        </div>
        <p className="inline-note">
          Scarica JPG, RAF e video senza disinstallare WinUSB. Imposta la X-T30 su{" "}
          <strong>USB CARD READER</strong> e premi Leggi SD.
        </p>
        <div className="segmented-row">
          <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={handleScan}>
            {busy ? "Lettura..." : "Leggi SD"}
          </button>
          <button type="button" className="btn btn-sm" onClick={() => void openSdImportDir()}>
            Apri cartella
          </button>
        </div>
        <span className="recipe-meta" title={destDir}>
          Destinazione: {destDir}
        </span>
        {status && <span className="recipe-meta">{status}</span>}
      </article>

      {items.length > 0 && (
        <article className="bento-tile inspector-bento-card">
          <div className="tile-header">
            <h2 className="tile-title">
              File ({selected.size}/{items.length})
            </h2>
            <button type="button" className="reset-mini-btn" onClick={toggleAll}>
              {selected.size === items.length ? "Deseleziona" : "Tutti"}
            </button>
          </div>

          <div className="segmented-row">
            <button
              type="button"
              className="btn btn-sm btn-primary"
              disabled={busy || selected.size === 0}
              onClick={() => void handleDownload()}
            >
              Scarica selezionati ({selected.size})
            </button>
          </div>

          <div
            style={{
              display: "flex",
              flexDirection: "column",
              gap: "0.3rem",
              maxBlockSize: "340px",
              overflowY: "auto",
            }}
          >
            {items.map((item) => {
              const checked = selected.has(item.handle);
              return (
                <label
                  key={item.handle}
                  className="recipe-item"
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: "0.5rem",
                    cursor: "pointer",
                  }}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={() => toggleItem(item.handle)}
                  />
                  <span style={{ flex: 1, minInlineSize: 0, overflow: "hidden", textOverflow: "ellipsis" }}>
                    <strong>{item.filename}</strong>
                  </span>
                  <span className="evf-badge">{item.format_label}</span>
                  <span className="recipe-meta tabular">{formatBytes(item.size_bytes)}</span>
                </label>
              );
            })}
          </div>
        </article>
      )}
    </>
  );
});
