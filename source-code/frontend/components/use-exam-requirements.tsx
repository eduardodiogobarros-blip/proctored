import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";

export function useExamRequirements(onViolationDuringExam?: () => void) {
  const [hasBrowserOpen, setHasBrowserOpen] = useState(true);
  const [isCameraReady, setIsCameraReady] = useState(false);
  const [detectedCameras, setDetectedCameras] = useState<MediaDeviceInfo[]>([]);
  const [cameraError, setCameraError] = useState<string | null>(null);
  const [mediaStream, setMediaStream] = useState<MediaStream | null>(null);
  const streamRef = useRef<MediaStream | null>(null);

  const scanForCameras = useCallback(async () => {
    try {
      const devices = await navigator.mediaDevices.enumerateDevices();
      const vids = devices.filter((d) => d.kind === "videoinput");
      setDetectedCameras(vids);
      setCameraError(vids.length === 0 ? "No camera detected (/dev/video0 missing)." : null);
      return vids;
    } catch (err: any) {
      setCameraError(err?.message || "Failed to scan cameras.");
      return [];
    }
  }, []);

  const requestCameraPermission = useCallback(async () => {
    try {
      setCameraError(null);
      if (streamRef.current) streamRef.current.getTracks().forEach((t) => t.stop());
      const s = await navigator.mediaDevices.getUserMedia({ video: true, audio: false });
      streamRef.current = s;
      setMediaStream(s);
      setIsCameraReady(true);
      await scanForCameras();
      return s;
    } catch (err: any) {
      setIsCameraReady(false);
      setMediaStream(null);
      setCameraError(err?.message || "Camera permission denied or unavailable.");
      await scanForCameras();
      return null;
    }
  }, [scanForCameras]);

  useEffect(() => { scanForCameras(); }, [scanForCameras]);

  useEffect(() => {
    const check = async () => {
      const open = await invoke<boolean>("has_open_browser");
      setHasBrowserOpen(open);
      if (open && onViolationDuringExam) onViolationDuringExam();
    };
    check();
    const id = setInterval(check, 2000);
    return () => clearInterval(id);
  }, [onViolationDuringExam]);

  return {
    hasBrowserOpen,
    isCameraReady,
    detectedCameras,
    cameraError,
    scanForCameras,
    requestCameraPermission,
    mediaStream,
    streamRef,
    allRequirementsMet: !hasBrowserOpen && isCameraReady,
  };
}
