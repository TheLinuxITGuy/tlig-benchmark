# Readings that need extra permission

TLIG Benchmark runs as you and never asks for your password just to show a reading. Linux keeps a few readings for administrators. The app says **Access restricted** for those instead of showing a zero.

| Reading | Why it is restricted |
|---|---|
| CPU package power (`/sys/class/powercap`) | Precise power readings have been used to work out secrets inside other programs (the PLATYPUS attack) |
| Memory type, speed and slots (`/sys/firmware/dmi/tables/DMI`) | The same table holds serial numbers |
| Disk use, open files and graphics use of other users' programs | They are private to that user |
| Drive health (SMART) | It needs direct access to the drive. The app shows it for NVMe and SATA drives when UDisks2 is running |

If there is another power sensor, such as the battery or the graphics driver, the app uses that and says what it covers.

## Allow the CPU power reading

Only do this on a computer whose other users you trust. It lets members of the `wheel` group read the counters. Debian and Ubuntu call that group `sudo`.

```bash
echo 'z /sys/devices/virtual/powercap/*/*/energy_uj 0440 root wheel - -' | sudo tee /etc/tmpfiles.d/tlig-power.conf
sudo systemd-tmpfiles --create /etc/tmpfiles.d/tlig-power.conf
```

To undo it, delete that file and restart the computer.

## Allow the memory details

```bash
echo 'z /sys/firmware/dmi/tables/DMI 0440 root wheel - -' | sudo tee /etc/tmpfiles.d/tlig-memory.conf
sudo systemd-tmpfiles --create /etc/tmpfiles.d/tlig-memory.conf
```

## Services and apps

Starting or stopping a system service and uninstalling a package do need an administrator. For those, the system's own password window appears. If nothing appears, install a polkit agent such as `hyprpolkitagent` or `polkit-gnome`.
