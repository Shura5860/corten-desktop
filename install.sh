#!/usr/bin/env bash
# ==============================================================================
# Corten Desktop Environment - Installation & Packaging Script
# Pure Rust Wayland Desktop Environment
# ==============================================================================

set -euo pipefail

if [[ "${CORTEN_FORCE_BUILD:-0}" == "1" || ! -x "target/release/corten-compositor" ]]; then
    if [[ "${EUID}" -eq 0 ]]; then
        echo "Error: release binaries not found in target/release/." >&2
        echo "Please run 'cargo build --release --workspace' as your normal user before running 'sudo ./install.sh'." >&2
        exit 1
    fi
    echo "==> Building Corten Desktop Environment (Release Profile)..."
    if [[ "${CORTEN_ENABLE_CAPTURE:-0}" == "1" ]]; then
        cargo build --release --workspace --features corten-capture-session/ffmpeg
    else
        cargo build --release --workspace
    fi
else
    echo "==> Using existing release binaries from target/release/..."
fi

PREFIX="${PREFIX:-/usr/local}"
BIN_DIR="${PREFIX}/bin"
SHARE_DIR="${PREFIX}/share"
WAYLAND_SESSIONS_DIR="${SHARE_DIR}/wayland-sessions"
APPLICATIONS_DIR="${SHARE_DIR}/applications"
SYSTEMD_USER_DIR="${PREFIX}/lib/systemd/user"

echo "==> Installing binaries to ${BIN_DIR}..."
sudo install -d "${BIN_DIR}"
sudo install -m 755 target/release/corten-compositor "${BIN_DIR}/corten-compositor"
sudo install -m 755 target/release/corten-session "${BIN_DIR}/corten-session"
sudo install -m 755 target/release/corten-welcome "${BIN_DIR}/corten-welcome"
sudo install -m 755 target/release/corten-panel "${BIN_DIR}/corten-panel"
sudo install -m 755 target/release/corten-launcher "${BIN_DIR}/corten-launcher"
sudo install -m 755 target/release/corten-notify "${BIN_DIR}/corten-notify"
sudo install -m 755 target/release/corten-settings "${BIN_DIR}/corten-settings"
sudo install -m 755 target/release/corten-lock "${BIN_DIR}/corten-lock"
sudo install -m 755 target/release/corten-greeter "${BIN_DIR}/corten-greeter"
sudo install -m 755 target/release/corten-widgets "${BIN_DIR}/corten-widgets"
sudo install -m 755 target/release/corten-files "${BIN_DIR}/corten-files"
sudo install -m 755 target/release/corten-monitor "${BIN_DIR}/corten-monitor"
sudo install -m 755 target/release/corten-snipper "${BIN_DIR}/corten-snipper"
sudo install -m 755 target/release/corten-wallpaper "${BIN_DIR}/corten-wallpaper"
sudo install -m 755 target/release/corten-polkit "${BIN_DIR}/corten-polkit"
sudo install -m 755 target/release/corten-portal "${BIN_DIR}/corten-portal"
sudo install -m 755 target/release/cortenctl "${BIN_DIR}/cortenctl"
sudo install -m 755 target/release/corten-ai "${BIN_DIR}/corten-ai"
sudo install -m 755 target/release/corten-forge "${BIN_DIR}/corten-forge"
sudo install -m 755 target/release/corten-update "${BIN_DIR}/corten-update"
if [[ "${CORTEN_ENABLE_CAPTURE:-0}" == "1" ]]; then
    sudo install -m 755 target/release/corten-capture-service "${BIN_DIR}/corten-capture-service"
fi

echo "==> Installing corten-terminal wrapper to ${BIN_DIR}/corten-terminal..."
sudo install -m 755 scripts/corten-terminal "${BIN_DIR}/corten-terminal"
if [[ -f scripts/corten-enable-greeter ]]; then
    sudo install -m 755 scripts/corten-enable-greeter "${BIN_DIR}/corten-enable-greeter"
fi

echo "==> Installing system wallpapers and icons..."
sudo install -d /usr/share/backgrounds/corten
if [[ -d assets/wallpapers ]]; then
    sudo install -m 644 assets/wallpapers/* /usr/share/backgrounds/corten/
fi
if [[ -d assets/icons/hicolor ]]; then
    sudo install -d "${SHARE_DIR}/icons/hicolor"
    sudo cp -r assets/icons/hicolor/* "${SHARE_DIR}/icons/hicolor/"
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        sudo gtk-update-icon-cache -f -t "${SHARE_DIR}/icons/hicolor" || true
    fi
fi
sudo install -d /usr/share/pixmaps
if [[ -f assets/logo.png ]]; then
    sudo install -m 644 assets/logo.png /usr/share/pixmaps/corten.png
fi
if [[ -f assets/logos/ai_concept1_aura_core.png ]]; then
    sudo install -m 644 assets/logos/ai_concept1_aura_core.png /usr/share/pixmaps/corten-ai.png
fi

echo "==> Installing XDG Desktop Portal configuration & D-Bus service..."
sudo install -d /usr/share/xdg-desktop-portal/portals
sudo tee /usr/share/xdg-desktop-portal/portals/corten.portal > /dev/null << 'EOF'
[portal]
DBusName=org.freedesktop.impl.portal.desktop.corten
Interfaces=org.freedesktop.impl.portal.ScreenCast;org.freedesktop.impl.portal.Screenshot;org.freedesktop.impl.portal.FileChooser;org.freedesktop.impl.portal.Settings;
UseIn=Corten;corten;
EOF
sudo install -d /usr/share/dbus-1/services
sudo tee /usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.corten.service > /dev/null << EOF
[D-BUS Service]
Name=org.freedesktop.impl.portal.desktop.corten
Exec=${BIN_DIR}/corten-portal
EOF
if [[ -f corten-portal/corten-portals.conf ]]; then
    sudo install -m 644 corten-portal/corten-portals.conf /usr/share/xdg-desktop-portal/corten-portals.conf
fi

echo "==> Installing PAM profile for corten-lock..."
if [[ -d /etc/pam.d && ! -f /etc/pam.d/corten-lock ]]; then
    sudo tee /etc/pam.d/corten-lock > /dev/null << 'EOF'
#%PAM-1.0
auth include login
account include login
EOF
fi

echo "==> Installing optional systemd user services..."
sudo install -d "${SYSTEMD_USER_DIR}"
sudo install -m 644 systemd/corten-session.service "${SYSTEMD_USER_DIR}/corten-session.service"
sudo install -m 644 systemd/corten-aura.service "${SYSTEMD_USER_DIR}/corten-aura.service"
sudo install -m 644 systemd/corten-update.service "${SYSTEMD_USER_DIR}/corten-update.service"
sudo install -m 644 systemd/corten-update.timer "${SYSTEMD_USER_DIR}/corten-update.timer"
if [[ "${CORTEN_ENABLE_CAPTURE:-0}" == "1" ]]; then
    sudo install -m 644 systemd/corten-capture.service "${SYSTEMD_USER_DIR}/corten-capture.service"
    sudo sed -i '/Environment=XDG_SESSION_TYPE=wayland/a Environment=CORTEN_ENABLE_CAPTURE=1' \
        "${SYSTEMD_USER_DIR}/corten-session.service"
fi
if [[ "${PREFIX}" != "/usr/local" ]]; then
    sudo sed -i "s#^ExecStart=.*#ExecStart=${BIN_DIR}/corten-session#" \
        "${SYSTEMD_USER_DIR}/corten-session.service"
    sudo sed -i "s#^ExecStart=.*#ExecStart=${BIN_DIR}/corten-ai --daemon#" \
        "${SYSTEMD_USER_DIR}/corten-aura.service"
    sudo sed -i "s#^ExecStart=.*#ExecStart=${BIN_DIR}/corten-update check#" \
        "${SYSTEMD_USER_DIR}/corten-update.service"
fi

echo "==> Installing Wayland session entry..."
sudo install -d "${WAYLAND_SESSIONS_DIR}"
sudo install -d /usr/share/wayland-sessions
sudo tee "${WAYLAND_SESSIONS_DIR}/corten.desktop" > /dev/null << 'EOF'
[Desktop Entry]
Name=Corten Desktop
Comment=Pure Rust Modular Wayland Desktop Environment
Exec=corten-session
Type=Application
DesktopNames=Corten
Keywords=wayland;compositor;rust;desktop;
EOF
if [[ "${WAYLAND_SESSIONS_DIR}" != "/usr/share/wayland-sessions" ]]; then
    sudo install -m 644 "${WAYLAND_SESSIONS_DIR}/corten.desktop" /usr/share/wayland-sessions/corten.desktop
fi

echo "==> Installing desktop files for applications..."
sudo install -d "${APPLICATIONS_DIR}"
for desk in assets/applications/*.desktop; do
    if [[ -f "${desk}" ]]; then
        sudo install -m 644 "${desk}" "${APPLICATIONS_DIR}/$(basename "${desk}")"
    fi
done

echo "==> Corten Desktop Environment installed successfully!"
if [[ -t 0 && -x "${BIN_DIR}/corten-enable-greeter" ]]; then
    read -r -p "Enable Corten Greeter (greetd) login screen automatically? [Y/n]: " enable_greeter
    if [[ -z "${enable_greeter}" || "${enable_greeter}" =~ ^[EeYy]$ ]]; then
        sudo "${BIN_DIR}/corten-enable-greeter"
    fi
fi
echo "You can now log in via Corten Greeter / Display Manager by selecting 'Corten Desktop' or launch directly from TTY using: corten-session"
