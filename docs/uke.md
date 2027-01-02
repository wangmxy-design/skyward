# Xiaomi Pad 7 (uke, SM7675)

The device file is [`devices/uke.toml`](../devices/uke.toml). This page records what the tablet
needed and why each option is set the way it is, so the port can be maintained against later
stock builds.

Stock: HyperOS `OS4.0.4.0.XOZCNXM` (Android 17). The panel is 3200x2136 and scans landscape; the
tablet layout is the one the pages already have (`is_split()` takes it at 1163x776 dp).

## Display

- `max_refresh = 120`: the panel offers 50/60/90/120/144 Hz. Stock Android reads UBWC-compressed
  buffers, so 144 Hz costs it about 1.9 GB/s; a recovery hands the display uncompressed frames,
  and 144 Hz would need about 3.9 GB/s. The panel underruns every frame at that rate
  (`DSI: underrun` in the kernel log) and shows only the top band of the frame. 120 Hz is the
  panel's own preferred rate and does not underrun.
- `keep_scanout_on_blank = true`: neither resting the panel in its own low power mode nor turning
  the display off gives a picture back on this one - the backlight comes on with a black frame.
  The display is kept running behind a dark backlight instead.
- `max_brightness = 4095`: `panel0-backlight` runs to 4095, while the panel's device tree gives its
  normal maximum on a scale of its own, so the slider only reached about a tenth of the range.

## Touch

The panel is a Novatek NT36532 behind Xiaomi's touch layer (`xiaomi_touch` + `nt36532_touch`, both
loaded by `[modules]`, since the stock `vendor_boot` recovery module list does not carry them).
The controller hands 60x40 raw THP frames to the phone's own touch service,
`vendor.xiaomi.hw.touchfeature-service`, which decodes them against the OEM mapping; nothing is
reported on the kernel's direct-touch device once it runs.

- `[[service]]` starts that service after the modules, as the stock recovery does: it must not be
  started before the touch nodes exist (`/sys/class/touch/touch_dev/abnormal_event`), or its THP
  daemon gives up for good (`TpThpInitFail`).
- The service, its three libraries and its configuration are kept in the image (`/skyward/touch`,
  put there with `--add`), not read from the vendor partition, so touch works even where that
  partition's own folder is not there. The touch panel's own firmware goes in the loader's first
  folder (`system/etc/firmware`), where the driver asks for it by name.
- The service links `libxml2`, which links the ICU libraries. The recovery ramdisk has none of
  them, and no partition keeps them outside an apex a recovery does not mount. They are put into
  the image's `system/lib64` with `skyward-pack recovery --add`; take them from the phone's own
  system, or from another recovery built for the same build.
- `rotation = 270`: the controller reports portrait axes (X 0-21359, Y 0-31999) while the display
  scans landscape. 90 turns the picture out mirrored; 270 is right.
- `device = "Xiaomi Touch"` is kept as a fallback for a recovery where only the service's injected
  device reports touches. A name match only takes a device that is not `POINTER`: the docked
  keyboard's touchpad is also called `Xiaomi Touch` (a `hid-multitouch` pointer), and taking it
  first left the real direct-touch panel (`NVTCapacitiveTouchScreen`) unopened.

## WLAN

A QCA6750 on **icnss2** (not the PCIe `cnss2` path), with its own processor at
`9bb00000.remoteproc-wpss`. Four things have to hold at once:

1. Something starts WPSS. The phone's own `/vendor/etc/init/init.vendor.wlan.rc` does exactly two
   writes, in this order, and `[wlan] writes` copies them: `wlan_en_delay = 1000`, then
   `wpss_boot = 1`.
2. The firmware has to be reachable. `[firmware] partition = "modem"` mounts the firmware partition
   where the phone's table mounts it and shows it at `/firmware`, whose `image` folder the
   recovery's own ueventd searches: `qca6750/wpss.mdt` and the rest are there. Do **not** mount
   modem through `[partitions] mounted`, and do not `unshadow` `/vendor/firmware` while doing this:
   either one leaves `/firmware/image` holding the vendor's own eleven files instead of the modem
   image's, and WPSS cannot be booted.
3. The driver's settings file has to be reachable. The host driver asks the firmware loader for
   `wlan/qca_cld/qca6750/WCNSS_qcom_cfg.ini`, but the stock recovery's init binds the modem image
   over `/vendor/firmware`, which hides the vendor partition's copy. `[wlan] firmware` places it in
   the loader's first folder, `/etc/firmware`, from `/vendor/etc/wifi/qca6750/WCNSS_qcom_cfg.ini`.
   A partition may not be named here: `vendor` is a logical partition in super, and mounting it by
   name fails with ENOENT - the file is read from the running recovery's own mount instead. The
   file has stayed the same across the stock builds this port was checked against.
4. It only works from a cold boot: reloading `icnss2` after the fact does not bring the firmware
   handshake back, so any change here has to be checked across a reboot.

The factory address the installed system uses is in the persist partition
(`/mnt/vendor/persist/wlan/wlan_mac.bin`, `wlan0=684DB6A662C1` on this tablet); `[wlan] firmware`
places it in the loader's folder as well, so the recovery's `wlan0` carries the same address as
Android's (whose per-network address is randomised). A mount name is not used for it: `persist` is
already mounted, and naming it here makes the mount fail with EBUSY and takes the whole bring-up
down with it.

`icnss2_qmi: DMS QMI connection not established` appears on the phone's own system too, twice, and
the WLAN comes up anyway: this is the Wi-Fi-only tablet without a modem subsystem, and DMS is not
there at all. It is not the reason a bring-up fails; a missing settings file (the host driver's
probe returning -1) and a WPSS nobody started are.

## The system in the other slot: Windows or macOS (UniXNU)

A second system lives beside Android on the `esp` and `win` partitions and starts from slot B:
Windows as the Mu-Silicium UEFI payload in `boot_b`, macOS (UniXNU) as an XNU kernel in an
Android boot image there. `[other_slot]` makes the dual boot page list it and switch to it by the
boot control's own choice of slot, both ways, without writing any boot image - the page's own
switch would write the installed system's boot set into slot B and destroy that boot image.

`systems.rs::foreign` accepts the other slot when `esp`/`win` exist and `boot_b` is an
`ANDROID!` image whose kernel is small (< 16 MB, where Android's own is ~30 MB). The name shown
is read from the root volume in `win`: a `SHNGROOT` manifest means macOS / UniXNU, an NTFS boot
sector means Windows 11; the configuration's `name`/`version` are only the fallback. Switching
only sets the active slot, so a system in slot B can still only be left through its own
bootloader switch or `fastboot set_active a`.

## The docked keyboard

The magnetic keyboard is a Nanosic MCU on I2C `5-004c` (`compatible = "nanosic,803"`). Its
driver `nanosic_driver` (in `/vendor/lib/modules`, with `modules.dep` pulling in
`xiaomi_keyboard_driver` and `panel_event_notifier`) is added to `[modules] load`; it reads
the MCU's firmware version and reports HID devices: `Xiaomi Keyboard`, `Xiaomi Mouse`,
`Xiaomi Touch` (the touchpad), `Xiaomi Consumer` and `xiaomi keyboard WakeUp`.

- `input.rs` takes any input device that reports `KEY_A`, `KEY_Z` and `KEY_ENTER` as a
  keyboard (not the touch panel, not a buttons device), tracks Shift/Ctrl/Caps Lock from the
  modifier keys, and translates the US layout to `KbdKey`: letters, digits and their shifted
  symbols, space, Enter, Backspace, Tab, Esc, Delete, arrows, Home/End, Page Up/Down.
- `App::keyboard` routes a key by the page shown: the terminal gets characters (Ctrl makes
  control codes) plus arrow/Home/End/Delete escape sequences; the editor gets characters,
  Backspace/Enter, Tab and the editing keys; any page with a field (`typing()`), the search
  bar and the decrypt code get characters, Backspace and Enter.
- The touchpad's cursor is not wired: only the keyboard's keys work. Chinese text still comes
  from the on-screen pinyin keyboard.

## Self-contained image (no installed system needed)

`uke-20270102` on carries everything the recovery uses itself, so wiping Android and keeping only
this recovery (or putting Windows / macOS alone on the tablet) still boots and works:

- `[modules] sources = ["image"]` loads the drivers from `/skyward/modules` in the ramdisk. 42
  modules from the stock `vendor` / `system_dlkm` module sets, with their `modules.dep` merged:
  `msm_drm` (display), `xiaomi_touch` / `nt36532_touch` (touch), `nanosic_driver` (keyboard),
  `qti_battery_charger` / `charger_partition` (charging), `qca_cld3_qca6750` / `icnss2` / `rfkill`
  and their dependencies (WLAN).
- `/skyward/wlan/wpa_supplicant` and its 16 missing shared libraries in `/skyward/libs`,
  `/skyward/wlan/WCNSS_qcom_cfg.ini`, and `post_boot` scripts under `/skyward/scripts` rewritten to
  use `/system/bin/sh` and `/skyward/scripts/...`. The touch service's `/odm` resources
  (`libtouchreport.so`, `touch/*.xml|json`, tflite models, panel firmware) are added under
  `vendor/odm/...` (the ramdisk's `/odm/*` entries are symlinks to `/vendor/odm/*`).
- `/skyward/etc/fstab.qcom` is a bundled copy of the stock fstab, used where `/vendor/etc/fstab.qcom`
  is absent, so `modem` (WLAN firmware) and `persist` (MAC) still mount.
- `Wlan.extra_services` lets a supplicant register its vendor interface
  (`vendor.qti.hardware.wifi.supplicant.ISupplicantVendor/default`) with the service directory when
  the installed system's own VINTF descriptions are not there.
- `prepare` / `bring_up` keep going when `super` cannot be mounted: modules load, firmware and
  persist mount, the image's own services start, and the recovery's boot control
  (`ctl.start vendor.boot-qti`) is used for the slot. Properties read from the installed system
  fall back to the boot properties; keys/vendor steps are skipped.
- `read_mounts` still lists `[other_slot]` partitions when `slot_bases` fails.

The mount page, backups, decrypt and other `/data` pages have nothing to show without Android.
Raw needed files and the pack command live outside the repo (`_skyward/selfcontained`,
`_skyward/pack-selfcontained.sh`); the packed image is 71.7 MB in the ramdisk, leaving about
31.6 MB free in the 100 MB `recovery` partition.

## Updates from this fork

`skyward-net/src/github.rs` asks `api.github.com/repos/wangmxy-design/skyward/releases/latest`
and reads two release shapes: upstream's `vX.Y.Z` tags with `skyward-<tag>-<codename>-*.zip`
(single `.img` inside), and this fork's `uke-YYYYMMDD` tags with `skyward-<tag>.img` attached
directly (`upgrade::unzip` takes a non-zip file as the image whole). A fork tag's date maps to
semver `YYYY.MMDD`; `DeviceConfig.release_tag` (set in `devices/uke.toml`) names the release the
running image was packed for, and a newest tag on the same day is not newer. Without that note
the dated release is compared against `VERSION`.

The update page offers three routes, top to bottom: `官方` (GitHub's short-lived API address
then the github.com link), `gh-proxy.org` and `gh-proxy.com` (mirror prefix plus the release's
github.com link, with the plain link as fallback). The package is always checked by the
release's SHA-256, verified to be Skyward for `uke`, and written to the recovery partitions of
the slots that hold Skyward.

## The Windows partitions on the mount page

`esp` (vfat) and `win` (NTFS) are the other slot's partitions the mount page lists as well, put
there from `[other_slot] partitions`. Both are mounted read and written under `/mnt`: vfat by the
kernel, NTFS through the `ntfs-3g` the image carries - `mount.ntfs`, `libntfs-3g.so` and
`libfuse-lite.so` from the device's own recovery, as the kernel has no NTFS driver at all (its
filesystems are vfat, exfat and fuse). The switch on the row mounts and unmounts the same way the
slot's own partitions do.

Where Windows left the volume dirty or hibernated (Fast Startup, a crash), ntfs-3g refuses to
write to it: the row is then mounted read-only instead, with `Read-only` beside its mount point,
and the reason is logged. `force` on the ntfs-3g command line would write anyway and
`remove_hiberfile` would drop the hibernation file; neither is done from the pages.

macOS (UniXNU) uses the same `win` partition as its root volume, starting with the `SHNGROOT`
manifest of its APFS component images and `.vroot` trees. `skyward-block/src/probe.rs` recognizes
that magic as `shngroot`, and the mount page reports that the recovery cannot mount it:
the kernel has no APFS driver and nothing here verifies the vroot trees. `esp` stays a normal
FAT32 volume that mounts either way.

## Packing

```
skyward-pack recovery \
  --stock recovery.img \
  --binary skyward \
  --system-init system-init \
  --icu libicu.so \
  --config devices/uke.toml \
  --font MiSansVF.ttf --mono KirkMono-Regular.ttf --mono-license KirkMono-OFL.txt \
  --add libandroidicu.so:system/lib64/libandroidicu.so \
  --add libicui18n.so:system/lib64/libicui18n.so \
  --add libicuuc.so:system/lib64/libicuuc.so \
  --add libxml2.so:system/lib64/libxml2.so \
  --out skyward-uke.img
```

Build `skyward-icu` (`cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-icu`) for
the `libicu.so` the packer puts at `system/lib64/libicu.so`, which the C library loads for
character handling. The release image also adds the touch service and its three libraries
(`skyward/touch/`), the touch firmware (`system/etc/firmware/`), `ntfs-3g` (`mount.ntfs`,
`libntfs-3g.so`, `libfuse-lite.so`), and the bundled modules, libraries, WLAN files, scripts and
`/odm` touch resources listed under "Self-contained image" with `--add`. Set `release_tag` in `devices/uke.toml` to the tag of the
release being packed (`uke-YYYYMMDD`) before packing: the update check tells "up to date" by
comparing the newest release's tag with it.

Only `recovery_a` (and `recovery_b`, optionally) is written, so Android and a Windows install are
untouched.

## Advanced pages and charger limits

- **AVB page** (`crates/skyward/src/avb.rs`): flips the AVB flags in the vbmeta headers of
  both slots (verity and verification off), per partition, taking effect after a reboot.
- **Modules page** (`crates/skyward/src/modules.rs`): lists the Magisk/KernelSU modules in
  `/data/adb/modules` (id, name, version, enabled, removal pending) and lets each be
  disabled/enabled or marked for removal.
- **Charger limits** (`[battery] input_current` / `charge_current`): written by the
  recovery at start; uke sets both to 2 A. The USB input limit reads back the port's own
  capability (500 mA on a PC's SDP port), so it only rises on a charger that offers more.
- **system_dlkm** is read by the kernel's own name first, but only where that folder
  keeps its modules flat; uke's stock tree is nested (`kernel/...`), so the flat
  `/system_dlkm/flatten/lib/modules` folder is used there.
