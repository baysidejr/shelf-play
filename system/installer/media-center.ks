# What the USB installer does by itself. The owner picks the disk, and nothing is erased before that.
bootc --source-imgref=registry:@IMAGE@ --target-imgref=@IMAGE@
bootloader --append="rootflags=compress=zstd:1"
rootpw --lock
firstboot --disable
reboot

# After an installation in text mode, the installer would choose a system without a picture.
%post
systemctl set-default graphical.target
%end

# The system makes its own account when it starts. With Secure Boot, the computer asks once whether it may
# trust the key of the base system. It wants to hear a password then, which is universalblue.
%post
key="$(ls /etc/pki/akmods/certs/akmods-ublue.der /usr/share/ublue-os/sb_pubkey.der 2>/dev/null | head -1)"
if [[ -d /sys/firmware/efi && -n "$key" ]]; then
  mokutil --timeout -1 || true
  printf 'universalblue\nuniversalblue\n' | mokutil --import "$key" || true
fi
%end
