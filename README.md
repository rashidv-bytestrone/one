# OneApp

A small, lightweight macOS desktop app built in **Rust** (with [CPUI](https://github.com/DEEIX-AI/cpui) + `wry`) that puts Bytestrone web portals in a single native window with shared, persistent Microsoft Entra ID SSO.

## Included Portals
- **Timesheet** — `https://one.bytestrone.com/timesheet` (`⌘1`)
- **Care** — `https://one.bytestrone.com/care` (`⌘2`)
- **Appraisal** — `https://one.bytestrone.com/appraisal` (`⌘3`)
- **Group Management** — `https://internal.bytestrone.com/group-management` (`⌘4`)
- **Add your own:** Click `+` (`⌘⇧N`) and enter any name + slug, or press `⌘K` for the App Hub.

## Install Locally on macOS (Builds From Source)
Requires Xcode Command Line Tools (`xcode-select --install`); Rust is installed automatically if missing.

```bash
curl -fsSL https://raw.githubusercontent.com/rashidv-bytestrone/one/main/scripts/install-mac.sh | bash
```

Or clone and run manually:

```bash
git clone https://github.com/rashidv-bytestrone/one.git
cd one
./scripts/install-mac.sh
```

## Build `.app` & `.dmg`
```bash
./scripts/package-mac.sh
```
