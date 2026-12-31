# Sealo

**Vietnamese voice typing for Windows and Mac. Press a key, speak, and the words land at your cursor, in any app.**

Sealo runs entirely on your own computer. There is no account and no cloud, it needs no GPU, and it is small enough to forget about: about 2 MB of programs and
roughly 20 MB of memory while it waits.

![The six themes of Sealo while somebody is speaking](docs/bars.webp)

## Highlights

- **Works everywhere.** Browsers, chat apps, editors, Office: if you can type there, you can talk there.
- **Private.** Speech is recognized on your own CPU. Sealo stores neither your voice nor what you said.
- **Vietnamese first, English welcome.** Everyday English words mixed into a Vietnamese sentence usually come out right.
- **A dictionary you control.** Teach it the names and terms it keeps mishearing. Search, edit in place, or paste two columns from Excel.
- **Regular expressions** for those who want them: `/ba\s?(xeo|seo)/ = Paseo`.
- **Your key, your way.** Any key or combination, such as `F9` or `Ctrl + Alt`. Hold it to talk, or press once to start and once to stop.
- **Live draft.** Optionally watch the words appear while you are still speaking.
- **Six themes.** Glass, Black, Smiley, Pixel, Orb and Clay. Drag the bar wherever you want it.
- **English and Vietnamese interface.**

## Install

### Windows

1. Download [**Sealo-Setup.exe**](https://github.com/truongezgg/sealo-dictation/releases/latest/download/Sealo-Setup.exe) and open it. Sealo installs itself and starts; it
   needs no administrator rights.
2. On the first start, click **Download** to fetch the speech model (39 MB, once).
3. Put the cursor in any text field, hold **F9**, speak, and let go.

Sealo lives next to the clock. Click its icon for the settings, right-click it to pause or quit. To update, open a newer `Sealo-Setup.exe`; your settings stay.

> The setup is not code-signed, so Windows SmartScreen may warn you: choose **More info**, then **Run anyway**. If you would rather not trust a download,
> build Sealo yourself as described below.

Requires 64-bit Windows 10 or 11 and a microphone.

### Mac (beta)

1. Download [**Sealo.dmg**](https://github.com/truongezgg/sealo-dictation/releases/latest/download/Sealo.dmg), open it and drag Sealo into **Applications**.
2. Open Sealo. The app is not notarized by Apple, so macOS blocks it the first time: go to **System Settings > Privacy & Security**, scroll down and choose
   **Open Anyway**.
3. Allow the **microphone**, and turn Sealo on under **Privacy & Security > Accessibility**. It needs that to notice your key and to paste the words. Then quit Sealo and
   open it again.
4. Click **Download** under **Models**, put the cursor in any text field, hold the **right Option** key, speak, and let go.

Requires macOS 14 or newer, on an Apple or Intel chip. After an update macOS may ask for the Accessibility permission again: remove Sealo from the list and add it back.
Settings, dictionary and model are in `~/Library/Application Support/Sealo`.

## Settings

![The settings window, one page in each theme](docs/settings.png)

| Page | What it is for |
|---|---|
| **Talk** | The key, hold or press, the microphone, the live draft |
| **Theme** | The six themes and where the bar shows |
| **Dictionary** | Misheard words and their corrections |
| **Models** | Download or delete the speech model |
| **General** | Interface language, start with Windows |

On Windows, everything Sealo keeps is in `%LOCALAPPDATA%\Programs\Sealo`: `sealo.ini` (settings), `dictionary.txt` and `models\`. Uninstall it from **Settings > Apps** like any
other program.

### Dictionary and regular expressions

Each entry is a pair, `heard = right`. Plain words match whole words in any case, and the right words also help the model to hear better. An entry between slashes is
a regular expression instead; it is applied after the plain words:

```
gu gồ = Google
/ba\s?(xeo|seo|sẹo)/ = Paseo
/phiên bản (\d+) chấm (\d+)/ = v$1.$2
/\s*xuống dòng\s*/ = \n
```

Supported: `.` `[a-z]` `[^a-z]` `\d` `\w` `\s` `\b` `^` `$` `( )` `(?: )` `|` `*` `+` `?` `{2,5}` and lazy `*?` `+?`; in the replacement `$0` to `$9`, `\n`, `\t`.
Case is ignored. Look-around and back-references are not supported.

## How it works

```
sealo.exe  ── microphone, hot key, bar, settings ──►  tinyasr-server.exe  ── TinyASR on the CPU ──►  text
```

- **`app/`** is a native Windows program in Rust with no third-party crates. It draws its own interface and calls Windows directly.
- **`mac/`** is the Mac app: a small Swift shell around the same drawing, dictionary and model code from `app/`.
- **`server/`** wraps [TinyASR](https://github.com/dkaraush/tinyasr) and listens on `127.0.0.1:7946` only. The model is loaded when you start to speak and
  released after ten idle minutes.
- The model comes from [Telegram's official upload](https://huggingface.co/TelegramMessenger/TinyASR), pinned to one revision and checked by SHA-256.

Measured on Windows with an Intel Core i5-11400:

| | Memory | CPU |
|---|---|---|
| Waiting | about 10 MB (app) + 11 MB (server) | 0 % |
| Recognizing | about 10 MB (app) + 56 MB (server) | a 6-second sentence takes 0.5 to 1 second |
| Live draft on | the same | about 1.2 cores while you speak |

### Use the server from your own programs

The server speaks the same protocol as OpenAI's transcription endpoint, for mono 16-bit WAV files:

```
curl -F file=@speech.wav http://127.0.0.1:7946/v1/audio/transcriptions
{"text":"Xin chào, tôi đang làm việc."}
```

Requests from web pages are refused.

## Build from source

You need [Rust](https://rustup.rs) 1.88 or newer. Sealo is developed with the `x86_64-pc-windows-gnu` toolchain.

```powershell
git clone https://github.com/truongezgg/sealo-dictation
cd sealo-dictation
.\build.ps1
```

The finished programs are in `dist\`.

On a Mac, with Rust and Xcode's command line tools, run `./build-mac.sh`. It makes `dist/Sealo.dmg` for both kinds of chips.

## Known limits

- Text cannot be inserted into windows that run as administrator, unless Sealo does too.
- Sealo pastes through the clipboard and puts your copied text back afterwards. Formatting of the copied text is lost; pictures and files are left alone.
- The model understands Vietnamese. Whole sentences in English are hit and miss.
- Sealo stays quiet while a League of Legends match is in front.

## License

Copyright 2026 truongezgg. Sealo is **source-available, not open source**. Under the [PolyForm Strict License 1.0.0](LICENSE) you may read the code, and
download and run Sealo for noncommercial purposes. Commercial use, changes and redistribution are not permitted. For anything else, please open an issue and ask.

TinyASR, included in `vendor/tinyasr`, belongs to its authors and stays under the [Apache License 2.0](vendor/tinyasr/LICENSE); see
[THIRD-PARTY.md](THIRD-PARTY.md). Sealo is an independent project and is not affiliated with Telegram.
