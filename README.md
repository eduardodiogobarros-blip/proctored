# Proctored Exam Environment (Demo Build) — Installation & Development Guide
Download **[v2.2.1 GitHub Release](https://github.com/eduardodiogobarros-blip/proctored/releases/tag/v2.2.1)**. 

## Overview of Custom Features
1. **Browser Detection & Session Enforcement:** Checks active OS processes every 2 seconds. Prevents starting the exam while any web browser (`chrome`, `firefox`, `msedge`, `brave`, `opera`, `vivaldi`, `safari`) is open. If a browser is opened mid-exam, the recording stops, the session token is revoked, and the user is returned to the Login screen.
2. **Camera Verification & Live Recording:** Requires an active webcam (`/dev/video0`) with a live preview modal before starting. Automatically records the exam session in `.mp4` format to `~/exam-env/exam-recordings/`.
3. **Offline Single-Question Demo Mode:** Includes a **Generate Demo Token** button on the Login page and a single multiple-choice question for testing without backend servers.

![Proctored Exam Environment Demo](./assets/demo.gif)

---

## Option A: Installing & Running the Pre-Built Packages (For Testers)

### 1. Runtime Dependencies (Ubuntu / Debian)
Ensure `ffmpeg` (required for camera capture/recording) and WebKitGTK runtime libraries are installed:
```bash
sudo apt update && sudo apt install -y ffmpeg libwebkit2gtk-4.1-0 libgtk-3-0
```

### 2. Clean Previous Installations (Optional)
If an older version or previous test recordings exist on the system, remove them first:
```bash
sudo apt remove --purge -y exam-environment exam-env 2>/dev/null || true
rm -rf ~/exam-env
```

### 3. Install or Run
* **Using `.deb` (Recommended for Ubuntu / Debian):**
  ```bash
  sudo apt install -y "./installers/Exam Environment_2.2.1_amd64.deb"
  ```
  *(Then launch **Exam Environment** from your Applications menu or run `exam-env` in the terminal).*
* **Using `.rpm` (Fedora / RHEL / openSUSE):**
  ```bash
  sudo rpm -i installers/Exam-Environment-2.2.1-1.x86_64.rpm
  ```
* **Using the Standalone Binary:**
  ```bash
  chmod +x installers/exam-env-linux-x86_64
  ./installers/exam-env-linux-x86_64
  ```

---

## Option B: Continuing Development from Source (For Developers)

### 1. Install Build & Runtime Dependencies (Ubuntu / Debian)
```bash
sudo apt update && sudo apt install -y git curl wget file build-essential unzip \
  libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev \
  librsvg2-dev gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-libav v4l2loopback-dkms ffmpeg npm
```

### 2. Install Rust & Bun
```bash
sudo snap install rustup --classic && rustup default stable
sudo npm install -g bun
```

### 3. Setup & Run in Development Mode
*(Note: Keep source code outside `~/exam-env` so it does not collide with `~/exam-env/exam-recordings/`).*
```bash
cp -r source-code ~/exam-env-src
cd ~/exam-env-src
cp sample.env .env
echo -e "\nENVIRONMENT=development\nVITE_MOCK_DATA=true" >> .env
bun install
bun run tauri dev
```

### 4. Building & Installing a Custom `.deb` Package
From the `~/exam-env-src` directory:
```bash
ENVIRONMENT=development VITE_MOCK_DATA=true bun run tauri build -- --bundles deb
sudo apt install -y ./target/release/bundle/deb/*.deb
```

---

## Using a Phone as a Webcam on Linux (If No Built-in Webcam Is Available)

1. Install **DroidCam** on your phone and connect your computer to the phone's Wi-Fi Hotspot (or the same local Wi-Fi network).
2. Load the virtual video device and pipe the stream to `/dev/video0`:
   ```bash
   sudo apt update
   sudo apt install -y v4l2loopback-dkms linux-headers-\$(uname -r)
   sudo modprobe -r v4l2loopback 2>/dev/null || true
   sudo modprobe v4l2loopback video_nr=0 card_label="Proctored" exclusive_caps=1
   ffmpeg -i http://<PHONE_IP>:<PHONE_PORT>/video -vf format=yuv420p -f v4l2 /dev/video0
   ```
   *(Keep this terminal running while testing the exam, and replace `<PHONE_IP>:<PHONE_PORT>` with the address shown in the DroidCam app, e.g., `192.168.1.190:4747`).*
