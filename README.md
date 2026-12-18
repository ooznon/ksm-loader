# ksm-loader

A single-file Windows tool for **K-Shoot MANIA v2** players:

- **Browse [ksm.dev](https://ksm.dev)** in a local web app — jacket art, music previews, difficulty badges, search & pagination
- **One-click install** songs straight into your K-Shoot MANIA `songs` folder (`.ksh` / `.kson`, Japanese filenames handled, zip wrappers auto-flattened)
- **Convert your own `.ksh` charts to JSON** — chart loader ported from [unnamed-sdvx-clone](https://github.com/Drewol/unnamed-sdvx-clone) and extended for the KSM v2 chart format

No installer, no dependencies, no admin rights needed. Just `ksm-loader.exe`.

## Quick start

1. Put `ksm-loader.exe` anywhere (e.g. next to your game).
2. In **Windows File Explorer**, double-click **`Start KSM Loader Web.bat`** — or in a terminal: `ksm-loader.exe --serve`
   (code editors such as OpenCode may display the `.bat` as text instead of running it)
   - Your browser opens `http://127.0.0.1:8721`
   - Keep the console window open while using the app; close it to stop.
3. First run: pick your **K-Shoot MANIA `songs` folder** when asked
   (saved in `ksm-loader-config.json` beside the exe; editable in the page header).
4. Search, click a jacket to **preview**, click **⬇ Install to game** — done.
   The button turns **✔ Installed**; songs already on disk are detected automatically.

## Requirements

- Windows 10/11, 64-bit
- K-Shoot MANIA v2
- Internet access to ksm.dev and its CDN

## Other modes

| Task | Command |
|---|---|
| Web app (default port 8721) | `ksm-loader.exe --serve` |
| Web app on another port | `ksm-loader.exe --serve 9000` |
| Web app with preselected songs folder | `ksm-loader.exe --serve --dir "C:\...\songs"` |
| Install one song by URL | `ksm-loader.exe --url https://ksm.dev/app/songs/<id> --dir "C:\...\songs"` |
| Interactive text menu | `ksm-loader.exe` |
| Convert one chart to JSON | `ksm-loader.exe mychart.ksh` (`-o out.json`, `--stdout`) |
| Batch-convert a folder of charts | `ksm-loader.exe --dir <folder>` |

## Notes & privacy

- The web app listens on **127.0.0.1 only** — it is not reachable from other devices.
- Song downloads go directly from ksm.dev / its CDN to your PC.
- Installed songs are tracked in one **`_ksm_loader_installed.json`** in the songs root; individual chart folders contain no loader metadata. Old per-chart metadata is migrated and removed automatically.
- Windows SmartScreen may warn about an unsigned exe: **More info → Run anyway**.
- Unofficial tool; not affiliated with ksm.dev or K-Shoot MANIA.
  ksm.dev is a community service — don't hammer it.

## Building from source

Install [Rust](https://rustup.rs), then:

```
cargo build --release
```

## Credits & license

- Chart loading logic is a port of **USC (unnamed-sdvx-clone)** by Drewol,
  MIT license: https://github.com/Drewol/unnamed-sdvx-clone
- Song metadata and downloads: **ksm.dev (Nautica)** — thanks to the community.
- This tool is released under the MIT license.
