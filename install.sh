#!/usr/bin/env bash
set -euo pipefail

INSTALL_BIN=/usr/local/bin/iamfs
MOUNT_POINT=/iam
FUSE_CONF=/etc/fuse.conf

# Build
cargo build --release

# Install binary
sudo install -m 755 target/release/iamfs "$INSTALL_BIN"
echo "Installed $INSTALL_BIN"

# Enable user_allow_other so non-root users can mount with -o allow_other
if grep -q '^user_allow_other' "$FUSE_CONF" 2>/dev/null; then
    echo "$FUSE_CONF already has user_allow_other"
else
    if grep -q '#user_allow_other' "$FUSE_CONF" 2>/dev/null; then
        sudo sed -i 's/#user_allow_other/user_allow_other/' "$FUSE_CONF"
    else
        echo 'user_allow_other' | sudo tee -a "$FUSE_CONF" > /dev/null
    fi
    echo "Enabled user_allow_other in $FUSE_CONF"
fi

# Create mount point
if [ ! -d "$MOUNT_POINT" ]; then
    sudo mkdir -p "$MOUNT_POINT"
    echo "Created mount point $MOUNT_POINT"
fi

echo
echo "Installation complete. To mount:"
echo "  iamfs -o allow_other,ro $MOUNT_POINT"
