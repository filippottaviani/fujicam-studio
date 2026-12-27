import { useCallback, useEffect, useRef, useState } from "react";
import { CameraRecipesPanel } from "./components/CameraRecipesPanel";
import { ColorLutPanel } from "./components/ColorLutPanel";
import { FramingPanel } from "./components/FramingPanel";
import { SdCardPanel } from "./components/SdCardPanel";
import { TopBar } from "./components/TopBar";
import { Viewfinder } from "./components/Viewfinder";
import {
  fetchBootstrap,
  fetchTelemetry,
  installOrRemoveVirtualCam,
  pushRenderSettings,
  setVirtualCamEnabled,
} from "./lib/bridge";
import type { BootstrapPayload, RenderSettings } from "./types/studio";

type InspectorTab = "color" | "framing" | "camera" | "sd";

const TABS: { id: InspectorTab; label: string }[] = [
  { id: "color", label: "Color" },
  { id: "framing", label: "16:9" },
  { id: "camera", label: "Camera" },
  { id: "sd", label: "SD Card" },
];

export function App() {
  const [data, setData] = useState<BootstrapPayload | null>(null);
  const [activeTab, setActiveTab] = useState<InspectorTab>("color");
  const [vcamBusy, setVcamBusy] = useState(false);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);

  useEffect(() => {
    void fetchBootstrap().then(setData);
  }, []);

  useEffect(() => {
    const timer = setInterval(async () => {
      const tel = await fetchTelemetry();
      if (tel) {
        setData((prev) => (prev ? { ...prev, telemetry: tel } : prev));
      }
    }, 500);
    return () => clearInterval(timer);
  }, []);

  const handleSettingsChange = useCallback((next: RenderSettings) => {
    setData((prev) => (prev ? { ...prev, settings: next } : prev));
    void pushRenderSettings(next);
  }, []);

  const handleToggleVirtualCam = useCallback(async () => {
    setData((prev) => {
      if (!prev) return prev;
      const nextState = !prev.telemetry.vcam.active_streaming;
      void setVirtualCamEnabled(nextState);
      return {
        ...prev,
        telemetry: {
          ...prev.telemetry,
          vcam: { ...prev.telemetry.vcam, active_streaming: nextState },
        },
      };
    });
  }, []);

  const handleRegisterDriver = useCallback(async () => {
    setVcamBusy(true);
    try {
      const registered = await installOrRemoveVirtualCam(false);
      setData((prev) =>
        prev
          ? {
              ...prev,
              telemetry: {
                ...prev.telemetry,
                vcam: { ...prev.telemetry.vcam, registered_in_os: registered },
              },
            }
          : prev
      );
    } finally {
      setVcamBusy(false);
    }
  }, []);

  const handleDevicesUpdated = useCallback(
    (usb_cameras: BootstrapPayload["usb_cameras"], uvc_devices: BootstrapPayload["uvc_devices"]) => {
      setData((prev) => (prev ? { ...prev, usb_cameras, uvc_devices } : prev));
    },
    []
  );

  if (!data) {
    return (
      <main
        style={{
          blockSize: "100dvh",
          display: "grid",
          placeItems: "center",
          fontFamily: "var(--font-mono)",
          color: "var(--text-secondary)",
        }}
      >
        Avvio motore GPU FujiCam Studio...
      </main>
    );
  }

  const handleTabKeyDown = (e: React.KeyboardEvent, idx: number) => {
    let nextIdx = idx;
    if (e.key === "ArrowRight") nextIdx = (idx + 1) % TABS.length;
    else if (e.key === "ArrowLeft") nextIdx = (idx - 1 + TABS.length) % TABS.length;
    else if (e.key === "Home") nextIdx = 0;
    else if (e.key === "End") nextIdx = TABS.length - 1;
    else return;

    e.preventDefault();
    const target = TABS[nextIdx];
    setActiveTab(target.id);
    tabRefs.current[nextIdx]?.focus();
  };

  return (
    <div className="studio-shell">
      <TopBar
        telemetry={data.telemetry}
        vcamBusy={vcamBusy}
        onToggleVirtualCam={handleToggleVirtualCam}
        onRegisterDriver={handleRegisterDriver}
      />

      <main className="studio-bento-grid">
        <Viewfinder
          settings={data.settings}
          telemetry={data.telemetry}
          luts={data.luts}
          onChangeSettings={handleSettingsChange}
        />

        <aside className="inspector-column" aria-label="Controlli Studio">
          <div className="bento-tile tab-strip" role="tablist" aria-label="Sezioni di controllo">
            {TABS.map((tab, idx) => {
              const selected = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  id={`tab-${tab.id}`}
                  ref={(el) => {
                    tabRefs.current[idx] = el;
                  }}
                  type="button"
                  role="tab"
                  className="tab-btn"
                  aria-selected={selected}
                  tabIndex={selected ? 0 : -1}
                  onClick={() => setActiveTab(tab.id)}
                  onKeyDown={(e) => handleTabKeyDown(e, idx)}
                >
                  {tab.label}
                </button>
              );
            })}
          </div>

          <div
            role="tabpanel"
            aria-labelledby={`tab-${activeTab}`}
            className="inspector-scroll"
          >
            {activeTab === "color" && (
              <ColorLutPanel
                settings={data.settings}
                luts={data.luts}
                presets={data.presets}
                onChange={handleSettingsChange}
              />
            )}
            {activeTab === "framing" && (
              <FramingPanel settings={data.settings} onChange={handleSettingsChange} />
            )}
            {activeTab === "camera" && (
              <CameraRecipesPanel
                activeSource={data.telemetry.active_source}
                usbCameras={data.usb_cameras}
                uvcDevices={data.uvc_devices}
                recipes={data.recipes}
                onDevicesUpdated={handleDevicesUpdated}
              />
            )}
            {activeTab === "sd" && <SdCardPanel />}
          </div>
        </aside>
      </main>
    </div>
  );
}
