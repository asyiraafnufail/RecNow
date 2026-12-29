import { useEffect, useState } from "react";
import { cancelRegion, confirmRegion, getConfig } from "../lib/ipc";

interface DragRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export function RegionOverlay() {
  const [monitorId, setMonitorId] = useState<string>("\\\\.\\DISPLAY1");
  const [origin, setOrigin] = useState<{ x: number; y: number } | null>(null);
  const [rect, setRect] = useState<DragRect | null>(null);

  useEffect(() => {
    getConfig()
      .then((cfg) => {
        if (cfg.source.monitor_id) {
          setMonitorId(cfg.source.monitor_id);
        }
      })
      .catch(() => {});

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void cancelRegion();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const handleMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    setOrigin({ x: e.clientX, y: e.clientY });
    setRect({ x: e.clientX, y: e.clientY, width: 0, height: 0 });
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!origin) return;
    const x = Math.min(origin.x, e.clientX);
    const y = Math.min(origin.y, e.clientY);
    const width = Math.abs(e.clientX - origin.x);
    const height = Math.abs(e.clientY - origin.y);
    setRect({ x, y, width, height });
  };

  const handleMouseUp = () => {
    if (!origin || !rect) return;
    setOrigin(null);
    if (rect.width < 32 || rect.height < 32) {
      setRect(null);
      return;
    }
    const scaleFactor = window.devicePixelRatio || 1;
    void confirmRegion({
      monitor_id: monitorId,
      x: rect.x,
      y: rect.y,
      width: rect.width,
      height: rect.height,
      scale_factor: scaleFactor,
    });
  };

  const scale = window.devicePixelRatio || 1;
  const physW = rect ? Math.floor(rect.width * scale) & ~1 : 0;
  const physH = rect ? Math.floor(rect.height * scale) & ~1 : 0;

  return (
    <div
      className="fixed inset-0 cursor-crosshair select-none"
      style={{
        backgroundColor: rect ? "transparent" : "rgba(0, 0, 0, 0.35)",
      }}
      onMouseDown={handleMouseDown}
      onMouseMove={handleMouseMove}
      onMouseUp={handleMouseUp}
    >
      {rect && rect.width > 0 && rect.height > 0 && (
        <div
          style={{
            position: "absolute",
            left: rect.x,
            top: rect.y,
            width: rect.width,
            height: rect.height,
            border: "2px solid var(--accent-blue)",
            boxShadow: "0 0 0 9999px rgba(0, 0, 0, 0.35)",
            pointerEvents: "none",
          }}
        >
          <span
            className="tabular-nums px-2 py-0.5 text-[11px] font-medium rounded-[4px]"
            style={{
              position: "absolute",
              left: 0,
              top: -24,
              backgroundColor: "var(--accent-blue)",
              color: "#FFFFFF",
              whiteSpace: "nowrap",
            }}
          >
            {physW} x {physH}
          </span>
        </div>
      )}

      <div
        className="px-3 py-1.5 rounded-[6px] text-[12px]"
        style={{
          position: "fixed",
          bottom: 24,
          left: "50%",
          transform: "translateX(-50%)",
          backgroundColor: "rgba(18, 19, 22, 0.9)",
          border: "1px solid var(--border)",
          color: "var(--text-primary)",
          pointerEvents: "none",
        }}
      >
        Drag to select area | Press Esc to cancel
      </div>
    </div>
  );
}
