import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export function CameraPreview({
  active = true,
  width = "100%",
  height = "100%",
}: {
  stream?: MediaStream | null;
  active?: boolean;
  width?: string;
  height?: string;
}) {
  const [frameSrc, setFrameSrc] = useState<string | null>(null);

  useEffect(() => {
    if (!active) return;
    let mounted = true;

    const fetchFrame = async () => {
      try {
        const dataUrl = await invoke<string>("get_camera_frame");
        if (mounted) setFrameSrc(dataUrl);
      } catch {
        // Ignore transient busy frames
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
