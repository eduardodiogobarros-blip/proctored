# Proctored Exam Environment (Demo Build) — Installation & Development Guide
Download pre-built packages from **[GitHub Releases (v2.2.2)]([https://github.com](https://github.com/eduardodiogobarros-blip/proctored/releases))** or grab the latest CI builds from **[GitHub Actions](https://github.com)**.

## Overview of Custom Features
1. **Cross-Platform Browser Detection & Session Enforcement:** Checks active browsers every 2 seconds (`sysinfo` process scan on Linux; uncloaked visible desktop window + executable check on Windows so background WebView2/Edge helpers do not trigger false positives). Prevents starting the exam while any web browser (`chrome`, `chromium`, `firefox`, `msedge`, `brave`, `opera`, `vivaldi`, `zen`, `arc`) is open. If a browser is opened mid-exam, the recording stops, the session token is revoked, and the user is returned to the Login screen.
2. **Camera Verification & Live Recording:** Requires an active webcam (`/dev/video0` on Linux; DirectShow on Windows) with a live preview modal before starting, and records the exam session in `.mp4` format to `~/exam-env/exam-recordings/` (or `%USERPROFILE%\exam-env\exam-recordings\` on Windows).
3. **Automatic Windows FFmpeg Setup:** On Windows, launching **Exam Environment** checks for `ffmpeg.exe` and automatically installs it via WinGet (or downloads the portable FFmpeg build to `%LOCALAPPDATA%\exam-env\ffmpeg\bin\`) if missing.
4. **Offline Single-Question Demo Mode:** Includes a **Generate Demo Token** button on the Login page and a single multiple-choice question for testing without backend servers.

![Proctored Exam Environment Demo](./assets/demo.gif)

---

## Option A: Installing & Running Pre-Built Packages (For Testers)

### Linux (Ubuntu / Debian / Fedora)
1. **Install Runtime Dependencies (Ubuntu / Debian):**
   ```bash
   sudo apt update && sudo apt install -y ffmpeg libwebkit2gtk-4.1-0 libgtk-3-0
   ```
2. **Clean Previous Installations (Optional):**
   ```bash
   sudo apt remove --purge -y exam-environment exam-env 2>/dev/null || true
   rm -rf ~/exam-env
   ```
3. **Install or Run from `installers/` (or [GitHub Releases v2.2.2](https://github.com)):**
   * **Using `.deb` (Recommended for Ubuntu / Debian):**
     ```bash
     sudo apt install -y "./installers/Exam Environment_2.2.1_amd64.deb"
     ```
     *(You can safely ignore any `N: Download is performed unsandboxed as root...` notice from `apt`.)*
   * **Using `.rpm` (Fedora / RHEL / openSUSE):**
     ```bash
     sudo rpm -i "./installers/Exam Environment-2.2.1-1.x86_64.rpm"
     ```
   * **Using the Standalone Binary:**
     ```bash
     chmod +x ./installers/exam-env-linux-x86_64
     ./installers/exam-env-linux-x86_64
     ```
4. **Launch the Application:**
   * Open your Ubuntu **Applications** menu and click **Exam Environment**, or run `exam-env` in your terminal.

### Windows (Windows 10 / 11)
1. **Download the Windows Installers (`v2.2.2`):**
   * Download the Windows installer files from **[GitHub Releases (v2.2.2)](https://github.com)** (or locate them inside `installers/`).
2. **Install or Run:**
   * **NSIS Installer (Recommended):** Double-click `Exam Environment_2.2.1_x64-setup.exe` and follow the setup wizard.
   * **MSI Installer:** Double-click `Exam Environment_2.2.1_x64_en-US.msi`.
   * **Standalone Executable:** Run `exam-env.exe` directly.
3. **First Launch Setup:**
   * Ensure **Microsoft Edge WebView2** is installed (pre-installed on Windows 11; downloadable from Microsoft for Windows 10).
   * On first launch, **Exam Environment** automatically checks for `ffmpeg.exe` and installs it if not present.
   * Ensure a working webcam is connected and close all web browser windows before starting the exam.

---

## Option B: Continuing Development from Source (For Developers)

### Linux (Ubuntu / Debian)
1. **Install Build & Runtime Dependencies:**
   ```bash
   sudo apt update || true
   sudo apt install -y git curl wget file build-essential unzip \
     libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev libsoup-3.0-dev \
     libxdo-dev libssl-dev libayatana-appindicator3-dev \
     librsvg2-dev gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
     gstreamer1.0-libav v4l2loopback-dkms ffmpeg
   ```
2. **Install Rust & Bun:**
   ```bash
   BUN_URL="https://bun.""sh/install"
   RUST_URL="https://sh.rustup.""rs"
   command -v bun >/dev/null || curl -fsSL "\$BUN_URL" | bash
   command -v cargo >/dev/null || curl --proto '=https' --tlsv1.2 -sSf "\$RUST_URL" | sh -s -- -y
   export PATH="\$HOME/.bun/bin:HOME/.cargo/bin:PATH"
   ```
3. **Setup, Generate Prisma Types & Run in Dev Mode:**
   ```bash
   cp -r source-code ~/exam-env-src
   cd ~/exam-env-src
   cp sample.env .env
   printf "\nENVIRONMENT=development\nVITE_MOCK_DATA=true\n" >> .env
   bun install
   bunx prisma generate --schema=./prisma/schema.prisma
   ENVIRONMENT=development VITE_MOCK_DATA=true bun run tauri dev
   ```
4. **Build Linux Packages (`.deb` & `.rpm`):**
   ```bash
   ENVIRONMENT=development VITE_MOCK_DATA=true bun run tauri build --bundles deb,rpm
   ```

### Windows (Windows 10 / 11)
1. **Install Prerequisites:**
   * **Microsoft C++ Build Tools** (Visual Studio Build Tools -> *Desktop development with C++*).
   * **Microsoft Edge WebView2** (pre-installed on Windows 11).
   * **Rust** (`rustup-init.exe`) and **Bun** (`powershell -c "irm bun.sh/install.ps1 | iex"`).
2. **Build from PowerShell inside `source-code`:**
   ```powershell
   copy sample.env .env
   Add-Content .env "`nENVIRONMENT=development`nVITE_MOCK_DATA=true"
   bun install
   bunx prisma generate --schema=./prisma/schema.prisma
   env:ENVIRONMENT="development"; env:VITE_MOCK_DATA="true"; bun run tauri build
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
