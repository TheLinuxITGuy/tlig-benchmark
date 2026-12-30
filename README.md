# 📊 TLIG Benchmark

![GitHub License](https://img.shields.io/github/license/TheLinuxITGuy/tlig-benchmark?style=for-the-badge&labelColor=%230B0E13&color=%234285F4)
![GitHub last commit](https://img.shields.io/github/last-commit/TheLinuxITGuy/tlig-benchmark?style=for-the-badge&labelColor=%230B0E13&color=%234285F4)

A system monitor, flight recorder and benchmark for Linux, written in [Blood](https://github.com/anomalyco/blood). See what your computer is doing, record it, play it back and measure how fast it is. Everything is free: no accounts, no ads, no paid version and no tracking. It follows your Omarchy theme and changes with it when you switch.

![Summary](screenshots/summary.png)

| Performance | Processes | Flight recorder |
|:---:|:---:|:---:|
| ![Performance](screenshots/performance.png) | ![Processes](screenshots/processes.png) | ![Flight recorder](screenshots/recorder.png) |
| **Benchmarks** | **Disk space** | **Screensaver** |
| ![Benchmarks](screenshots/benchmarks.png) | ![Disk space](screenshots/disk-space.png) | ![Screensaver](screenshots/screensaver.png) |

> [!NOTE]
> #### Supported Distros
> ![Static Badge](https://img.shields.io/badge/Omarchy-%230B0E13?style=for-the-badge&logo=arch%20linux&logoColor=%234285F4)
> ![Static Badge](https://img.shields.io/badge/Arch-%230B0E13?style=for-the-badge&logo=arch%20linux&logoColor=%234285F4)
> ![Static Badge](https://img.shields.io/badge/Debian-%230B0E13?style=for-the-badge&logo=debian&logoColor=%234285F4)
> ![Static Badge](https://img.shields.io/badge/Ubuntu-%230B0E13?style=for-the-badge&logo=ubuntu&logoColor=%234285F4)
> ![Static Badge](https://img.shields.io/badge/Fedora-%230B0E13?style=for-the-badge&logo=fedora&logoColor=%234285F4)

## Features

- **Summary and Performance.** Processor, every core, memory, graphics, disks, network, power, temperatures and fans, with up to an hour of history.
- **Processes.** Grouped by app, as a tree or as a list. End, suspend, change the priority, choose processors and see open files. It asks before it stops anything.
- **Flight recorder.** Record everything to a small file, then scrub through it later to see what happened. Recordings leave out command lines and user names, so they are safe to share.
- **Benchmarks.** 18 tests for the processor, memory, disk and graphics card, with a score, a history, a comparison and CSV or JSON export. [How scores work](docs/benchmarks.md).
- **Disk space.** A map of what fills your disk, the largest files, and what grew since the last scan.
- **Connections.** Which programs are open to the network, and to whom.
- **Services, startup apps, users, installed apps and drivers.** Start and stop services and read their logs, turn off startup apps, uninstall packages from pacman, apt, dnf, Flatpak and Snap.
- **App history.** What each app used over days, not only right now.
- **Popout window** with seven skins, and [your own](docs/skins.md) if you like.
- **Phone view.** Watch the computer from your phone's browser over your own network. It is encrypted, needs a code from the screen, and is off until you turn it on.
- **Screensaver** driven by how busy the computer is, and a live notification area icon.
- **Honest readings.** A value that can't be measured says so. It is never shown as zero.
- **Comfortable.** Nine color themes, high contrast, text up to 200%, keyboard control, and menus in English, Spanish, French, German and Portuguese.

| Default | Dials | Traces | Columns | Terminal | Porthole |
|:---:|:---:|:---:|:---:|:---:|:---:|
| ![Default skin](screenshots/skins/default.png) | ![Dials skin](screenshots/skins/dials.png) | ![Traces skin](screenshots/skins/traces.png) | ![Columns skin](screenshots/skins/columns.png) | ![Terminal skin](screenshots/skins/terminal.png) | ![Porthole skin](screenshots/skins/porthole.png) |

## Install

Open a terminal, paste this with **Ctrl + Shift + V** and press Enter:

```bash
curl -fsSL https://raw.githubusercontent.com/TheLinuxITGuy/tlig-benchmark/main/install.sh | bash
```

It installs the build tools for your distro, downloads TLIG Benchmark into `~/tlig-benchmark`, builds it and installs it. Your password stays hidden while you type it. The first build also downloads the Blood compiler (about 80 MB) into that folder. After that, open **TLIG Benchmark** from your app launcher.

<details>
<summary>Manual install</summary>

### 1. Pick your distro

**Arch** (also Omarchy)

```bash
sudo pacman -S --needed git base-devel clang lld wayland libxkbcommon libxcb freetype2 harfbuzz fontconfig vulkan-icd-loader curl unzip hwdata
```

The window is drawn with Vulkan. If your computer has no Vulkan driver yet, add `vulkan-swrast`, which works everywhere.

**Debian** (12 or newer, also Ubuntu 24.04 or newer)

```bash
sudo apt update && sudo apt install -y git build-essential clang-19 lld-19 libwayland-dev libxkbcommon-dev libxcb1-dev libxcb-randr0-dev libfreetype-dev libharfbuzz-dev libfontconfig-dev libvulkan1 mesa-vulkan-drivers curl unzip hwdata
```

**Fedora** (41 or newer)

```bash
sudo dnf install -y git gcc make clang lld wayland-devel libxkbcommon-devel libxcb-devel freetype-devel harfbuzz-devel fontconfig-devel vulkan-loader mesa-vulkan-drivers curl unzip hwdata
```

### 2. Quick Launch

Run this in the same terminal. It downloads, builds, installs and opens TLIG Benchmark:

```bash
cd ~ && git clone https://github.com/TheLinuxITGuy/tlig-benchmark.git && cd tlig-benchmark && make && sudo make install && setsid -f tlig-benchmark
```

</details>

## Update or uninstall

To update, run the install command again, or:

```bash
cd ~/tlig-benchmark && git pull && make && sudo make install
```

```bash
cd ~/tlig-benchmark && sudo make uninstall
```

Your settings stay in `~/.config/tlig-benchmark`, and recordings, history and results in `~/.local/share/tlig-benchmark`, until you delete them.

<details>
<summary>Troubleshooting and other install options</summary>

| Problem | Fix |
|---|---|
| `Clang 19 or newer is missing` | Install the packages for your distro from the manual install. If your distro has no Clang 19, it is too old |
| `a development package is missing` | Install the packages for your distro from the manual install, then run `make` again |
| It isn't in the app launcher | Log out and back in once. Some desktops, such as Cinnamon on Linux Mint, only notice the first app in `/usr/local` after that. Until then, run `tlig-benchmark` in a terminal |
| The window doesn't open | Install a Vulkan driver: `vulkan-swrast` on Arch, `mesa-vulkan-drivers` on Debian, Ubuntu and Fedora |
| A reading says **Access restricted** | Linux keeps it for administrators. [How to allow it](docs/linux-permissions.md) |
| No password window for services or uninstalling | Install a polkit agent, such as `hyprpolkitagent` or `polkit-gnome` |
| The phone can't open the page | Allow the port in your firewall: `sudo ufw allow 8686/tcp` |

- **Without sudo:** `make install-user` and `make uninstall-user` use `~/.local`
- **Packagers:** `make install` honours `DESTDIR=` and `PREFIX=`
- **Tests:** `make test`, and `make test-cli` for the finished program
- **Updating from 0.1:** the folder `target` in `~/tlig-benchmark` was used by the old version. You can delete it to free some space

</details>

## Keys

| Key | What it does |
|---|---|
| Ctrl + 1 to 9 | Go to a page |
| Ctrl + F | Search |
| Ctrl + R | Start or stop recording |
| Space | Freeze the graphs |
| Ctrl + B | Show or hide the menu |
| Delete | End the selected process |
| F12 | Screensaver |

## Command line

```
tlig-benchmark                    open the window
tlig-benchmark FILE.tligtrace     open a recording
tlig-benchmark --page Processes   open on a page
tlig-benchmark --popout           only the popout window
tlig-benchmark --tray             only the notification area icon
tlig-benchmark --bench            run the benchmarks and print the results
tlig-benchmark --record 60        record for 60 seconds
tlig-benchmark --json             print every reading once
```

## Good to know

- Network use per program counts TCP only, because Linux doesn't count the rest per program.
- The phone's browser warns about the certificate, because your computer makes its own. The app shows a fingerprint you can compare.
- On Wayland the popout sits in a corner of the screen. Right click it to choose which one.
- Recordings are described in [docs/recordings.md](docs/recordings.md).

>[!NOTE]
> - The fonts are Barlow, Chakra Petch and IBM Plex Mono, under the SIL Open Font License. The icons are Phosphor, under the MIT license.
> - MIT licensed

## Star history

<a href="https://star-history.com/#TheLinuxITGuy/tlig-benchmark&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=TheLinuxITGuy/tlig-benchmark&type=Date&theme=dark">
    <img alt="Star history chart for TLIG Benchmark" src="https://api.star-history.com/svg?repos=TheLinuxITGuy/tlig-benchmark&type=Date">
  </picture>
</a>
