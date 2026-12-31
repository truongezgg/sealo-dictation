# Changelog

## 0.4.0

**Sealo runs on the Mac** (beta): macOS 14 or newer, Apple and Intel chips. It has the same themes, dictionary and speech model as on Windows.

- **Mac:** open `Sealo.dmg` and drag Sealo into Applications. The app is not notarized by Apple, so macOS blocks it the first time: open **System Settings > Privacy &
  Security**, scroll down and choose **Open Anyway**. Then allow the microphone and **Accessibility**, and open Sealo again. Hold the **right Option** key to talk.
- **Windows:** open `Sealo-Setup.exe`. Nothing changes except a few words in the settings; your settings and dictionary stay.

The Mac version is new and has had little use so far. Please report what does not work.

## 0.3.0

- The dictionary understands regular expressions: write the entry between slashes, such as `/ba\s?(xeo|seo)/ = Paseo`

The README lists what a pattern may contain. To update, open `Sealo-Setup.exe`; your settings and dictionary stay.

## 0.2.0

Alo is now called **Sealo**. Nothing else changes: the same light, offline Vietnamese voice typing for Windows.

**Install:** open `Sealo-Setup.exe`, then click **Download** in Sealo to fetch the speech model (39 MB, once). Hold **F9** in any text field and speak.

**Coming from Alo 0.1.0?** Quit and uninstall Alo first, in Settings > Apps. To keep your dictionary, copy `dictionary.txt` out of `%LOCALAPPDATA%\Programs\Alo` before
that, and put it into `%LOCALAPPDATA%\Programs\Sealo` afterwards.

The setup is not code-signed, so Windows SmartScreen may show a warning. Free for noncommercial use under the PolyForm Strict License 1.0.0.

## 0.1.0

First public release of Alo, Vietnamese voice typing for Windows.

**Install:** open `Alo-Setup.exe`, then click **Download** in Alo to fetch the speech model (39 MB, once). Hold **F9** in any text field and speak.

- Works in any app, entirely offline once the model is there
- Any key or combination, hold or press
- Personal dictionary with search and quick edit
- Optional live draft, six themes, English and Vietnamese interface

The setup is not code-signed, so Windows SmartScreen may show a warning. Free for noncommercial use under the PolyForm Strict License 1.0.0.
