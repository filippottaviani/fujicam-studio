import { memo, useEffect, useRef, useState } from "react";
import {
  downloadSdFile,
  fetchSdThumbnailUrl,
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
  const [thumbs, setThumbs] = useState<Record<number, string>>({});
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [progress, setProgress] = useState<{
    current: number;
    total: number;
    percent: number;
    filename: string;
    bytesDone: number;
    bytesTotal: number;
  } | null>(null);
  const cancelDownloadRef = useRef(false);
  const stopThumbsRef = useRef(false);
  const [destDir, setDestDir] = useState("OneDrive\\Pictures\\FujiCam Studio\\SD Import");
  const thumbsRef = useRef<Record<number, string>>({});
  thumbsRef.current = thumbs;

  useEffect(() => {
    void getSdImportDir().then(setDestDir);
    return () => {
      Object.values(thumbsRef.current).forEach((url) => URL.revokeObjectURL(url));
    };
  }, []);

  const loadThumbnails = async (list: PtpObjectInfo[]) => {
    stopThumbsRef.current = false;
    // Load thumbnails sequentially for the first 40 items; yield immediately if download starts
    const slice = list.slice(0, 40);
    for (const item of slice) {
      if (stopThumbsRef.current) break;
      if (thumbsRef.current[item.handle]) continue;
      const url = await fetchSdThumbnailUrl(item.handle);
      if (stopThumbsRef.current) break;
      if (url) {
        setThumbs((prev) => ({ ...prev, [item.handle]: url }));
      }
    }
  };

  const handleScan = async () => {
    setBusy(true);
    setStatus("Lettura scheda SD via PTP/WinUSB...");
    try {
      const list = await listSdObjects();
      setItems(list);
      setSelected(new Set());
      setStatus(
        list.length > 0
          ? `Trovati ${list.length} file sulla scheda SD. Caricamento anteprime...`
          : "Nessun file trovato sulla scheda SD."
      );
      void loadThumbnails(list);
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
    const queue = items.filter((item) => selected.has(item.handle));
    const bytesTotal = queue.reduce((sum, item) => sum + item.size_bytes, 0);
    let bytesDone = 0;
    let saved = 0;
    cancelDownloadRef.current = false;
    stopThumbsRef.current = true;

    setBusy(true);
    setStatus(`Download di ${queue.length} file in corso...`);
    setProgress({
      current: 0,
      total: queue.length,
      percent: 0,
      filename: queue[0]?.filename ?? "",
      bytesDone: 0,
      bytesTotal,
    });

    try {
      for (let i = 0; i < queue.length; i++) {
        if (cancelDownloadRef.current) {
          setStatus(`Download annullato (${saved}/${queue.length} salvati).`);
          return;
        }
        const item = queue[i];
        setProgress({
          current: i + 1,
          total: queue.length,
          percent: bytesTotal > 0 ? Math.round((bytesDone / bytesTotal) * 100) : Math.round((i / queue.length) * 100),
          filename: item.filename,
          bytesDone,
          bytesTotal,
        });
        await downloadSdFile(item.handle, item.filename);
        bytesDone += item.size_bytes;
        saved += 1;
        setProgress({
          current: i + 1,
          total: queue.length,
          percent: bytesTotal > 0 ? Math.round((bytesDone / bytesTotal) * 100) : Math.round(((i + 1) / queue.length) * 100),
          filename: item.filename,
          bytesDone,
          bytesTotal,
        });
      }
      setStatus(`✓ ${saved} file salvati in ${destDir}`);
    } catch (err) {
      setStatus(`Errore download (${saved}/${queue.length}): ${String(err)}`);
    } finally {
      setBusy(false);
      cancelDownloadRef.current = false;
    }
  };

  return (
    <>
      <article className="bento-tile inspector-bento-card" aria-busy={busy}>
        <div className="tile-header">
          <h2 className="tile-title">Download Foto (Scheda SD)</h2>
          <span className="field-value">WinUSB / PTP</span>
        </div>
        <p className="inline-note">
          Scarica JPG, RAF e video con anteprima senza disinstallare WinUSB. Imposta la X-T30 su{" "}
          <strong>USB CARD READER</strong> e premi Leggi SD.
        </p>
        <div className="segmented-row">
          <button
            type="button"
            className="btn btn-sm btn-primary"
            disabled={busy}
            onClick={handleScan}
          >
            {busy ? "Lettura..." : "Leggi SD"}
          </button>
          <button type="button" className="btn btn-sm" onClick={() => void openSdImportDir()}>
            Apri cartella
          </button>
        </div>
        <span className="recipe-meta" title={destDir}>
          Destinazione: {destDir}
        </span>
           </article>

      <div
        role="status"
        aria-live="polite"
        aria-atomic="true"
        className="recipe-meta"
      >
        {status ?? ""}
      </div>

      {items.length > 0 && (
        <article className="bento-tile inspector-bento-card" aria-busy={busy}>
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
              {busy ? "Download..." : `Scarica selezionati (${selected.size})`}
            </button>
            {busy && progress && (
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  cancelDownloadRef.current = true;
                }}
              >
                Annulla
              </button>
            )}
          </div>

          {progress && (
            <div className="download-progress">
              <div className="download-progress-header">
                <span>
                  {progress.current}/{progress.total} · {progress.filename}
                </span>
                <span className="tabular">{progress.percent}%</span>
              </div>
              <div
                className="download-progress-track"
                role="progressbar"
                aria-label="Avanzamento download scheda SD"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={progress.percent}
                aria-valuetext={`${progress.current}/${progress.total} - ${progress.filename} - ${progress.percent}% (${formatBytes(progress.bytesDone)} / ${formatBytes(progress.bytesTotal)})`}
              >
                <div
                  className="download-progress-fill"
                  style={{ inlineSize: `${progress.percent}%` }}
                />
              </div>
              <span className="recipe-meta tabular">
                {formatBytes(progress.bytesDone)} / {formatBytes(progress.bytesTotal)}
              </span>
            </div>
          )}

          <div
            style={{
              display: "flex",
              flexDirection: "column",
              gap: "0.35rem",
              maxBlockSize: "420px",
              overflowY: "auto",
            }}
          >
            {items.map((item) => {
              const checked = selected.has(item.handle);
              const thumbUrl = thumbs[item.handle];
              return (
                <label
                  key={item.handle}
                  className="recipe-item"
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: "0.5rem",
                    cursor: "pointer",
                    padding: "0.3rem 0.4rem",
                  }}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    aria-label={`${item.filename} (${item.format_label}, ${formatBytes(item.size_bytes)})`}
                    onChange={() => toggleItem(item.handle)}
                  />
                  <div
                    style={{
                      flex: "none",
                      inlineSize: 56,
                      blockSize: 42,
                      borderRadius: 4,
                      overflow: "hidden",
                      background: "#0d0f12",
                      border: "1px solid var(--border-hairline)",
                      display: "grid",
                      placeItems: "center",
                      fontSize: 9,
                      fontFamily: "var(--font-mono)",
                      color: "var(--text-muted)",
                    }}
                  >
                    {thumbUrl ? (
                      <img
                        src={thumbUrl}
                        alt=""
                        style={{
                          inlineSize: "100%",
                          blockSize: "100%",
                          objectFit: "cover",
                          display: "block",
                        }}
                      />
                    ) : (
                      item.format_label
                    )}
                  </div>
                  <div style={{ flex: 1, minInlineSize: 0, display: "flex", flexDirection: "column" }}>
                    <strong style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {item.filename}
                    </strong>
                    <span className="recipe-meta tabular">
                      {item.format_label} · {formatBytes(item.size_bytes)}
                    </span>
                  </div>
                </label>
              );
            })}
          </div>
        </article>
      )}
    </>
  );
});
