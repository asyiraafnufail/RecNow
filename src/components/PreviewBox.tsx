import { useEffect, useRef, useState } from "react";
import { startPreview, stopPreview } from "../lib/ipc";

interface PreviewBoxProps {
  active: boolean;
  sourceKey: string;
  resolutionLabel: string;
  emptyMessage?: string | null;
}

export function PreviewBox({
  active,
  sourceKey,
  resolutionLabel,
  emptyMessage,
}: PreviewBoxProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const bitmapRef = useRef<ImageBitmap | null>(null);
  const [hasFrame, setHasFrame] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setHasFrame(false);

    if (!active || emptyMessage) {
      void stopPreview();
      return () => {
        if (bitmapRef.current) {
          bitmapRef.current.close();
          bitmapRef.current = null;
        }
      };
    }

    const drawBitmap = (bmp: ImageBitmap) => {
      const canvas = canvasRef.current;
      if (!canvas) {
        bmp.close();
        return;
      }
      if (canvas.width !== bmp.width || canvas.height !== bmp.height) {
        canvas.width = bmp.width;
        canvas.height = bmp.height;
      }
      const ctx = canvas.getContext("2d");
      if (ctx) {
        ctx.drawImage(bmp, 0, 0);
      }
      if (bitmapRef.current) {
        bitmapRef.current.close();
      }
      bitmapRef.current = bmp;
      setHasFrame(true);
    };

    let decoding = false;
    startPreview((bytes) => {
      if (cancelled || decoding) {
        return;
      }
      decoding = true;
      const copy = new Uint8Array(bytes.byteLength);
      copy.set(bytes);
      const blob = new Blob([copy], { type: "image/jpeg" });
      createImageBitmap(blob)
        .then((bmp) => {
          if (cancelled) {
            bmp.close();
            return;
          }
          drawBitmap(bmp);
        })
        .catch(() => {
          // Ignore transient corrupt frame during source switches.
        })
        .finally(() => {
          decoding = false;
        });
    }).catch(() => {
      // Source may be minimized or unavailable; empty state text handles it.
    });

    return () => {
      cancelled = true;
      void stopPreview();
      if (bitmapRef.current) {
        bitmapRef.current.close();
        bitmapRef.current = null;
      }
    };
  }, [active, sourceKey, emptyMessage]);

  return (
    <div
      className="relative w-full aspect-video rounded-[8px] overflow-hidden flex items-center justify-center"
      style={{
        backgroundColor: "#0A0B0D",
        border: "1px solid var(--border)",
      }}
    >
      <canvas
        ref={canvasRef}
        className="w-full h-full object-contain"
        style={{ display: hasFrame && !emptyMessage ? "block" : "none" }}
        aria-label="Capture source preview"
      />

      {resolutionLabel && (
        <span
          className="tabular-nums px-2 py-0.5 text-[11px] rounded-[4px]"
          style={{
            position: "absolute",
            top: 8,
            right: 8,
            backgroundColor: "rgba(18, 19, 22, 0.85)",
            color: "var(--text-secondary)",
            border: "1px solid var(--border)",
          }}
        >
          {resolutionLabel} | Preview
        </span>
      )}

      {(emptyMessage || !hasFrame) && (
        <p
          className="text-[12px] text-center px-4"
          style={{ color: "var(--text-secondary)" }}
        >
          {emptyMessage ?? "Waiting for first frame from source."}
        </p>
      )}
    </div>
  );
}
