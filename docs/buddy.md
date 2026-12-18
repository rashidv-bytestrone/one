# OneApp Reminder Buddy Guide

The Reminder Buddy walks in from the bottom-left edge during your configured weekday reminder window (default **Monday–Friday, 18:00–18:30 local time**) and asks *"Have you filled your timesheet?"* with quick buttons: **Yes, already filled** (gives a thumbs-up and runs off to the right), **No, open Timesheet**, or **Remind me in 10 min** (`Escape` also snoozes).

You can customize both the **body pack** (animated sprite character) and the **head photo** in **Settings -> Reminder buddy**.

---

## Folder Layout in App Data

All user-installed buddy packs, processed head PNGs, settings, and schedule state live inside OneApp's local app data directory:

- **macOS:** `~/Library/Application Support/com.Bytestrone.One/buddy/`

```text
buddy/
├── config.json          # Reminder schedule, bubble text, active pack, default/custom head flag
├── schedule.json        # Daily randomized trigger target, snooze deadline, done-today state
├── packs/
│   └── <pack-id>/       # User-added body packs (copied here after validation)
│       ├── manifest.json
│       ├── idle_0.png
│       └── walk_0.png
└── heads/
    └── <pack-id>.png    # Processed 256×256 circular head PNG for each body pack
```

Built-in defaults (`default` pack **"Byte Buddy"** and the default circular mascot head) are embedded directly in the app binary so the feature works out of the box with no setup.

---

## How to Make a Body Pack

A body pack is a folder containing headless PNG sprite frames and a `manifest.json` file describing the animation and where the head attaches on each frame.

### 1. Draw Headless Body Frames

- Draw your character **without a head** facing **right** (OneApp flips frames horizontally automatically when the buddy walks left).
- Use **PNG** files with a **transparent background**.
- Every frame in a pack must share the **exact same pixel dimensions** (width and height between **32×32** and **512×512** px; `128×128` is a good reference size matching the built-in pack).
- Keep the neck/collar area clear so the circular head overlaps naturally at each frame's `head` anchor.

### 2. Write `manifest.json`

Create `manifest.json` at the root of your pack folder. Unknown JSON keys are rejected, so include only the fields defined below:

```json
{
  "name": "Byte Buddy",
  "fps": 8,
  "idle": [
    {
      "file": "idle_0.png",
      "head": {
        "x": 64,
        "y": 40,
        "size": 48,
        "rotation": 0.0,
        "bob": 0.0
      }
    },
    {
      "file": "idle_1.png",
      "head": {
        "x": 64,
        "y": 40,
        "size": 48,
        "rotation": 0.0,
        "bob": 1.5
      }
    }
  ],
  "walk": [
    {
      "file": "walk_0.png",
      "head": {
        "x": 65,
        "y": 40,
        "size": 48,
        "rotation": 3.0,
        "bob": 1.0
      }
    }
  ]
}
```

#### Field Reference

| Field | Required | Description |
| --- | --- | --- |
| `name` | Yes | Display name shown in Settings (**1–64 characters**, non-empty). |
| `fps` | Yes | Playback speed in frames per second (**1.0–30.0**). |
| `idle` | Yes | Array of **1–16** frame entries used while paused with the speech bubble. |
| `walk` | Yes | Array of **1–16** frame entries used while walking onto/off the screen. |
| `file` | Yes | Relative path to a `.png` file inside the pack folder (may use subfolders; no `..` or outside symlinks). |
| `head.x` | Yes | Horizontal **center** of the head in body-frame pixels (facing right). |
| `head.y` | Yes | Vertical base **center** of the head in body-frame pixels. |
| `head.size` | Yes | Rendered diameter of the circular head in body-frame pixels (**8.0** up to `max(width, height)`). |
| `head.rotation` | No | Optional head tilt in degrees clockwise (**-180.0 to 180.0**, default `0.0`). Mirrors automatically when walking left. |
| `head.bob` | No | Optional vertical offset in pixels added to `head.y` (default `0.0`). |

### 3. Validation Limits

OneApp validates every pack before loading or importing it and shows a readable error if anything is invalid (the app never crashes on broken packs):

- `manifest.json` size: max **64 KiB** (`65,536` bytes).
- Frame count: **1–16** `idle` frames, **1–16** `walk` frames, **max 32 total frames**.
- Frame PNG size: max **2 MiB** (`2,097,152` bytes) per file.
- Frame pixel dimensions: **32×32** to **512×512** px, uniform across all frames in the pack.
- Anchor bounds: finite numbers only; `head.x` and `head.y` within `-head.size ..= frame_dim + head.size`; `head.bob` within `-frame_height ..= frame_height`.

### 4. Install and Test Your Body Pack

1. Open OneApp **Settings** (`Settings` tab / button).
2. Scroll to **Reminder buddy**.
3. Click **Add body pack** and pick your pack folder.
   - OneApp validates the folder first. If valid, it copies only `manifest.json` and the referenced PNG frames into `buddy/packs/<pack-id>/` and selects the new pack immediately.
   - If invalid, nothing is copied and the validation error appears below the picker.
4. Click **Preview now** (or choose **Test buddy now** from the menu bar tray) to see the live overlay walk across the screen.

You can also inspect packs locally during development with:

```sh
cargo run --bin OneApp -- --buddy-preview
cargo run --bin OneApp -- --buddy-demo
```

---

## How to Add a Head Photo

1. Open **Settings -> Reminder buddy**.
2. Click **Choose photo** and pick a **PNG** or **JPEG** image:
   - Max file size: **15 MiB** (`15,728,640` bytes).
   - Max image dimensions: **4096×4096** px (checked before full pixel decode).
   - JPEG camera **EXIF orientation** (`1`–`8`) is applied automatically so portrait photos stay upright.
3. In the **Crop Head Photo** window:
   - **Drag** the circular crop preview to center the face.
   - Adjust the **Zoom** slider (**1.0x–8.0x**) to frame the head.
   - Click **Save Head** to apply (or **Cancel** / `Escape` to discard).
4. The live **Preview** card in Settings immediately animates your selected body pack with the new head, and **Preview now** runs the full desktop overlay.

### Resetting or Removing a Photo

- **Reset to default head:** Switches the current body pack back to the built-in default mascot head without deleting your saved crop file.
- **Remove photo:** Deletes `buddy/heads/<pack-id>.png` from app data and switches back to the default head.

### Privacy & File Safety

- **Original photo untouched:** OneApp only reads the file you pick; your original photo is never modified, moved, or overwritten.
- **Offline only:** All decoding, cropping, resizing (`256×256` RGBA circular PNG), and compositing happen locally on your machine. Nothing is uploaded anywhere.
