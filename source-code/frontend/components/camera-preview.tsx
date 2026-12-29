import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

function checkFrameNotBlack(dataUrl: string): Promise<boolean> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const canvas = document.createElement("canvas");
        canvas.width = 32;
        canvas.height = 32;
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          resolve(true);
          return;
        }
        ctx.drawImage(img, 0, 0, 32, 32);
        const data = ctx.getImageData(0, 0, 32, 32).data;
        let sumLuma = 0;
        let maxLuma = 0;
        const pixels = 32 * 32;
        for (let i = 0; i < data.length; i += 4) {
          const luma = 0.299 * data[i] + 0.587 * data[i + 1] + 0.114 * data[i + 2];
          sumLuma += luma;
          if (luma > maxLuma) maxLuma = luma;
        }
        const avgLuma = sumLuma / pixels;
        resolve(avgLuma >= 12 || maxLuma >= 40);
      } catch {
        resolve(true);
      }
    };
    img.onerror = () => resolve(false);
    img.src = dataUrl;
  });
}

export function CameraPreview({
  active = true,
  width = "100%",
  height = "100%",
  onFrameValid,
}: {
  stream?: MediaStream | null;
  active?: boolean;
  width?: string;
  height?: string;
  onFrameValid?: (valid: boolean) => void;
}) {
  const [frameSrc, setFrameSrc] = useState<string | null>(null);

  useEffect(() => {
    if (!active) {
      setFrameSrc(null);
      onFrameValid?.(false);
      return;
    }
    let mounted = true;

    const fetchFrame = async () => {
      try {
        const dataUrl = await invoke<string>("get_camera_frame");
        const isNotBlack = await checkFrameNotBlack(dataUrl);
        if (mounted) {
          setFrameSrc(dataUrl);
          onFrameValid?.(isNotBlack);
        }
      } catch {
        if (mounted) {
          onFrameValid?.(false);
        }
      }
      if (mounted) {
        setTimeout(fetchFrame, 250);
      }
    };

    fetchFrame();
    return () => {
      mounted = false;
    };
  }, [active]);

  if (!frameSrc) {
    return (
      <div
        style={{
          width,
          height,
          backgroundColor: "#000",
          color: "#a0aec0",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          fontSize: "13px",
        }}
      >
        Loading camera feed...
      </div>
    );
  }

  return (
    <img
      src={frameSrc}
      alt="Live Camera Preview"
      style={{
        width,
        height,
        objectFit: "cover",
        display: "block",
      }}
    />
  );
}
