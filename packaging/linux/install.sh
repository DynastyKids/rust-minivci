#!/bin/sh
# Install MiniVCI-RS on Linux (also fine for Raspberry Pi as a remote server).
set -e
cd "$(dirname "$0")"
sudo install -Dm755 libmvci_j2534.so /usr/lib/passthru/0404/libmvci_j2534.so
sudo install -Dm755 mvci-server /usr/local/bin/mvci-server
sudo install -Dm755 mvci-config /usr/local/bin/mvci-config
sudo install -Dm644 99-minivci.rules /etc/udev/rules.d/99-minivci.rules
sudo udevadm control --reload-rules || true
sudo /usr/local/bin/mvci-config register
echo "Installed. Add yourself to the 'dialout' group for USB access: sudo usermod -aG dialout \$USER"
echo "To share the MiniVCI over Tailscale at boot:"
echo "  sudo install -Dm644 mvci-server.service /etc/systemd/system/mvci-server.service"
echo "  sudo systemctl enable --now mvci-server"
