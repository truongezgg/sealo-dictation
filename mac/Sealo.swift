// Sealo on a Mac: windows, keyboard, microphone and clipboard. Everything drawn, remembered or recognized comes from Rust (sealo.h).
import AVFoundation
import AppKit
import ServiceManagement

/// Text from Rust.
func take(_ text: UnsafeMutablePointer<CChar>?) -> String {
    guard let text else { return "" }
    defer { sealo_free(text) }
    return String(cString: text)
}

func t(_ vietnamese: String, _ english: String) -> String { sealo_flag(3) ? english : vietnamese }

let sizes: [CGFloat] = {
    var out = [Float](repeating: 0, count: 6)
    sealo_sizes(&out)
    return out.map { CGFloat($0) }
}()
let pageSize = NSSize(width: sizes[0], height: sizes[1])
let barSize = NSSize(width: sizes[2], height: sizes[3])
let lineSize = NSSize(width: sizes[4], height: sizes[5])

/// A picture of `size` points that Rust paints.
func picture(_ size: NSSize, _ scale: CGFloat, _ paint: (UnsafeMutablePointer<UInt32>, Int32, Int32) -> Void) -> CGImage? {
    let (w, h) = (Int(size.width * scale), Int(size.height * scale))
    var pixels = [UInt32](repeating: 0, count: w * h)
    paint(&pixels, Int32(w), Int32(h))
    let info = CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
    let data = pixels.withUnsafeBytes { Data($0) }
    guard let provider = CGDataProvider(data: data as CFData) else { return nil }
    return CGImage(
        width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGBitmapInfo(rawValue: info), provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
}

/// Rust asks for the signs of the menu, which are SF Symbols here.
func drawSymbol(_ name: UnsafePointer<CChar>?, _ points: Float, _ out: UnsafeMutablePointer<UInt8>?, _ side: Int32) {
    guard let name, let out else { return }
    let style = NSImage.SymbolConfiguration(pointSize: CGFloat(points), weight: .regular)
    guard let symbol = NSImage(systemSymbolName: String(cString: name), accessibilityDescription: nil)?.withSymbolConfiguration(style) else { return }
    let n = Int(side)
    var rgba = [UInt8](repeating: 0, count: n * n * 4)
    guard let context = CGContext(data: &rgba, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return }
    let shrink = min(1, CGFloat(n) / max(symbol.size.width, symbol.size.height))
    let size = NSSize(width: symbol.size.width * shrink, height: symbol.size.height * shrink)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    symbol.draw(in: NSRect(x: (CGFloat(n) - size.width) / 2, y: (CGFloat(n) - size.height) / 2, width: size.width, height: size.height))
    NSGraphicsContext.restoreGraphicsState()
    context.flush()
    for i in 0..<n * n { out[i] = rgba[i * 4 + 3] }
}

// MARK: - The microphone

/// 16 kHz mono from the chosen microphone, kept in memory only.
final class Recorder: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate {
    static let queue = DispatchQueue(label: "sealo.microphone")
    private let session = AVCaptureSession()
    private var pcm: [Int16] = []
    private var running = true
    /// Every new piece, and its loudness from 0 to 1.
    var heard: (([Int16], Float) -> Void)?

    static func microphones() -> [AVCaptureDevice] {
        AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone], mediaType: .audio, position: .unspecified).devices
    }

    init?(_ name: String) {
        super.init()
        let device = Recorder.microphones().first { $0.localizedName == name } ?? AVCaptureDevice.default(for: .audio)
        guard let device, let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else { return nil }
        let output = AVCaptureAudioDataOutput()
        output.audioSettings = [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16000, AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
        ]
        output.setSampleBufferDelegate(self, queue: Recorder.queue)
        guard session.canAddOutput(output) else { return nil }
        session.addInput(input)
        session.addOutput(output)
        Recorder.queue.async { self.session.startRunning() }
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput buffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard running, let block = CMSampleBufferGetDataBuffer(buffer) else { return }
        var piece = [Int16](repeating: 0, count: CMBlockBufferGetDataLength(block) / 2)
        guard !piece.isEmpty, CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: piece.count * 2, destination: &piece) == noErr else { return }
        pcm += piece
        let power = piece.reduce(Float(0)) { $0 + pow(Float($1) / 32768, 2) } / Float(piece.count)
        let level = min(max((10 * log10(max(power, 1e-9)) + 52) / 38, 0), 1)
        DispatchQueue.main.async { self.heard?(piece, level) }
    }

    /// Stops; everything heard goes to `then` on the main thread.
    func finish(_ then: @escaping ([Int16]) -> Void) {
        Recorder.queue.async {
            self.running = false
            self.session.stopRunning()
            let all = self.pcm
            DispatchQueue.main.async { then(all) }
        }
    }
}

// MARK: - The bar and the line of words

/// Shows one picture. The bar's can be dragged and has a cross; the line lets clicks through.
final class PictureView: NSView {
    var image: CGImage? { didSet { layer?.contents = image } }
    var onPress: ((NSPoint) -> Bool)?  // true: the click was for the cross
    var onDrop: (() -> Void)?
    private var grip: NSPoint?
    var dragging: Bool { grip != nil }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.contentsGravity = .resize
    }
    required init?(coder: NSCoder) { nil }
    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        if onPress?(convert(event.locationInWindow, from: nil)) == true { return }
        grip = event.locationInWindow
    }
    override func mouseDragged(with event: NSEvent) {
        guard let grip, let window else { return }
        let mouse = NSEvent.mouseLocation
        window.setFrameOrigin(NSPoint(x: mouse.x - grip.x, y: mouse.y - grip.y))
    }
    override func mouseUp(with event: NSEvent) {
        guard grip != nil else { return }
        grip = nil
        onDrop?()
    }
}

func floating(_ size: NSSize) -> (NSPanel, PictureView) {
    let panel = NSPanel(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
    panel.level = .statusBar
    panel.isOpaque = false
    panel.backgroundColor = .clear
    panel.hasShadow = false
    panel.hidesOnDeactivate = false
    panel.isReleasedWhenClosed = false
    panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    let view = PictureView(frame: NSRect(origin: .zero, size: size))
    panel.contentView = view
    return (panel, view)
}

// MARK: - The settings window

final class PageView: NSView {
    var onClick: ((Int32) -> Void)?
    var atLogin: () -> Bool = { false }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override func draw(_ dirty: NSRect) {
        let scale = window?.backingScaleFactor ?? 2
        guard let context = NSGraphicsContext.current?.cgContext, let image = picture(bounds.size, scale, { sealo_page($0, $1, $2, Float(scale), atLogin()) }) else { return }
        context.saveGState()
        context.translateBy(x: 0, y: bounds.height)
        context.scaleBy(x: 1, y: -1)
        context.interpolationQuality = .none
        context.draw(image, in: bounds)
        context.restoreGState()
    }
    override func mouseDown(with event: NSEvent) {
        let (at, scale) = (convert(event.locationInWindow, from: nil), window?.backingScaleFactor ?? 2)
        window?.makeFirstResponder(self)
        onClick?(sealo_click(Float(at.x * scale), Float(at.y * scale)))
    }
    override func scrollWheel(with event: NSEvent) {
        if abs(event.scrollingDeltaY) > 2, event.momentumPhase == [] {
            sealo_scroll(event.scrollingDeltaY > 0 ? -1 : 1)
            needsDisplay = true
        }
    }
    override func keyDown(with event: NSEvent) {}  // no beep while a new key is chosen
}

// MARK: - The app

enum State { case idle, recording, stopping, working }
enum Mode: Int32 { case opening, listening, working, done, failed }

final class App: NSObject, NSApplicationDelegate, NSTextFieldDelegate, NSWindowDelegate {
    static let shared = App()
    private var status: NSStatusItem?
    private var paused = false

    private var state = State.idle
    private var recorder: Recorder?
    private var feed: UnsafeMutableRawPointer?
    private var clip: Int32 = 0

    private var mode = Mode.done
    private var why = ""
    private var since = Date(), started = Date()
    private var seconds: UInt32 = 0
    private var level: Float = 0, loud: Float = 0
    private var show: CGFloat = 0
    private var words = "", drawnWords = ""
    private var timer: Timer?
    private lazy var bar = floating(barSize)
    private lazy var line = floating(lineSize)

    // the key: held now, and no other key since it went down
    private var held = false, clean = false
    private var pasting = Date.distantPast
    private var kept: (items: [NSPasteboardItem], change: Int)?

    private var window: NSWindow?
    private var page: PageView?
    private var fields: [NSTextField] = []
    private var area: NSScrollView?
    private var seen: UInt32 = 0

    func applicationDidFinishLaunching(_ note: Notification) {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.target = self
        item.button?.action = #selector(statusClicked)
        item.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])
        status = item
        look()
        bar.1.onPress = { [weak self] at in
            guard let self, self.crossShown, sealo_on_cross(Float(at.x), Float(at.y)) else { return false }
            self.cancel()
            return true
        }
        bar.1.onDrop = { [weak self] in self?.dropped() }
        line.0.ignoresMouseEvents = true

        let events: NSEvent.EventTypeMask = [.keyDown, .keyUp, .flagsChanged]
        NSEvent.addGlobalMonitorForEvents(matching: events) { [weak self] in self?.key($0) }
        NSEvent.addLocalMonitorForEvents(matching: events) { [weak self] event in
            guard let self else { return event }
            if sealo_flag(4) {
                self.capture(event)
                return nil
            }
            self.key(event)
            return event
        }
        AVCaptureDevice.requestAccess(for: .audio) { _ in }
        let trusted = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary)
        if !sealo_ready() || !trusted {
            openSettings()
            if !trusted { tell(accessNote) }
        }
    }

    private var accessNote: String {
        t("Bật Sealo trong Cài đặt hệ thống > Quyền riêng tư > Trợ năng, rồi mở lại Sealo.", "Turn Sealo on in System Settings > Privacy > Accessibility, then open it again.")
    }

    func applicationShouldHandleReopen(_ app: NSApplication, hasVisibleWindows: Bool) -> Bool {
        openSettings()
        return false
    }

    func applicationWillTerminate(_ note: Notification) {
        restoreClipboard()
        sealo_stop()
    }

    // MARK: the key

    private static let sides: [UInt16: (bit: UInt32, mask: UInt)] = [
        59: (2, 0x1), 62: (2, 0x2000), 58: (1, 0x20), 61: (1, 0x40), 56: (4, 0x2), 60: (4, 0x4), 55: (8, 0x8), 54: (8, 0x10),
    ]
    private func modifiers(_ flags: NSEvent.ModifierFlags) -> UInt32 {
        (flags.contains(.option) ? 1 : 0) | (flags.contains(.control) ? 2 : 0) | (flags.contains(.shift) ? 4 : 0) | (flags.contains(.command) ? 8 : 0)
    }

    /// Every key, seen from the background; never stored.
    private func key(_ event: NSEvent) {
        if paused || Date() < pasting || sealo_flag(4) { return }
        let packed = sealo_key()
        let (want, mods, code, toggle) = (UInt16(packed & 0xffff), packed >> 16, event.keyCode, sealo_flag(0))
        let now = modifiers(event.modifierFlags)
        if !sealo_only_modifiers() {
            guard event.type != .flagsChanged, code == want else { return }
            if event.type == .keyDown {
                if !event.isARepeat, now == mods { press() }
            } else if !toggle {
                release()
            }
            return
        }
        let down = event.type == .flagsChanged ? App.sides[code].map { event.modifierFlags.rawValue & $0.mask != 0 } ?? false : event.type == .keyDown
        let on = want == 0 ? now == mods : code == want ? down : held
        let other = want == 0 ? event.type != .flagsChanged || now & ~mods != 0 : code != want
        if down, other, held {
            clean = false  // shortcuts are not for us
            if !toggle, state == .recording { cancel() }
        }
        if on, !held {
            (held, clean) = (true, true)
            if !toggle { press() }
        } else if !on, held {
            held = false
            if !toggle { release() } else if clean { press() }
        }
    }

    private func press() {
        if state == .recording, sealo_flag(0) { release() } else if state == .idle { start() }
    }

    private func release() {
        guard state == .recording else { return }
        state = .stopping
        // people let go on the last syllable
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.18) { self.finish() }
    }

    /// A key while the settings ask for a new one.
    private func capture(_ event: NSEvent) {
        if event.type == .flagsChanged, let side = App.sides[event.keyCode] {
            let now = modifiers(event.modifierFlags)
            if event.modifierFlags.rawValue & side.mask != 0 {
                if now == side.bit { seen = 0 }
                seen |= now
                sealo_seen(seen)
            } else if now == 0 {
                let all = seen | side.bit
                _ = all.nonzeroBitCount > 1 ? sealo_set_key(0, all, false) : sealo_set_key(event.keyCode, 0, false)
                seen = 0
                look()
            }
        } else if event.type == .keyDown {
            _ = sealo_set_key(event.keyCode, modifiers(event.modifierFlags), event.keyCode == 53)
            seen = 0
            held = false
            look()
        }
        page?.needsDisplay = true
    }

    // MARK: speaking

    private func start() {
        guard sealo_ready() else {
            sealo_show_page(3)
            return openSettings()
        }
        if AVCaptureDevice.authorizationStatus(for: .audio) == .denied {
            return fail(t("Sealo chưa được phép dùng micro", "Sealo may not use the microphone"))
        }
        guard let new = Recorder(take(sealo_get(1))) else { return fail(t("Không mở được micro", "Cannot open the microphone")) }
        clip += 1
        (level, loud, seconds, started, words) = (0, 0, 0, Date(), "")
        set(.opening)
        if sealo_flag(2) {
            feed = sealo_live(clip) { clip, text in
                guard let text else { return }
                let words = String(cString: text)
                DispatchQueue.main.async { App.shared.live(clip, words) }
            }
        } else {
            DispatchQueue.global(qos: .userInitiated).async { sealo_warm() }
        }
        new.heard = { [weak self] piece, level in
            guard let self, self.recorder != nil else { return }
            self.loud = level
            if let feed = self.feed { sealo_live_feed(feed, piece, piece.count) }
            if self.mode == .opening {
                self.started = Date()
                self.set(.listening)
            }
        }
        recorder = new
        state = .recording
    }

    private func live(_ from: Int32, _ text: String) {
        if from == clip { words = text }
    }

    private func endFeed() {
        if let feed { sealo_live_end(feed) }
        feed = nil
    }

    /// Drops the sentence, also one that is being recognized.
    private func cancel() {
        clip += 1
        recorder?.finish { _ in }
        recorder = nil
        endFeed()
        (state, words) = (.idle, "")
        set(.done)
        since -= 2
    }

    private func finish() {
        guard state == .stopping, let old = recorder else { return }
        recorder = nil
        endFeed()
        state = .working
        set(.working)
        let mine = clip
        old.finish { pcm in
            guard mine == self.clip else { return }
            if pcm.count < 6400 { return self.cancel() }
            DispatchQueue.global(qos: .userInitiated).async {
                var ok = false
                let text = take(sealo_transcribe(pcm, pcm.count, &ok))
                DispatchQueue.main.async { if mine == self.clip { self.heard(text, ok) } }
            }
        }
    }

    private func heard(_ text: String, _ ok: Bool) {
        state = .idle
        clip += 1
        if !ok { return fail(text) }
        if text.isEmpty { return fail(t("Không nghe thấy gì", "Heard nothing")) }
        words = sealo_flag(2) ? text : ""
        paste(text + " ")
        set(.done)
    }

    // MARK: the words

    private func paste(_ text: String) {
        guard AXIsProcessTrusted() else { return fail(t("Chưa có quyền Trợ năng", "No Accessibility permission")) }
        let board = NSPasteboard.general
        // still our own text from a moment ago: keep what was there before it
        let before: [NSPasteboardItem]
        if let kept, kept.change == board.changeCount {
            before = kept.items
        } else {
            before = (board.pasteboardItems ?? []).map { old in
                let copy = NSPasteboardItem()
                for type in old.types { if let data = old.data(forType: type) { copy.setData(data, forType: type) } }
                return copy
            }
        }
        board.clearContents()
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.TransientType"))  // clipboard managers leave it alone
        board.writeObjects([item])
        kept = (before, board.changeCount)
        pasting = Date() + 0.4
        let source = CGEventSource(stateID: .privateState)
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: source, virtualKey: 9, keyDown: down)  // V
            event?.flags = .maskCommand
            event?.post(tap: .cghidEventTap)
        }
        let change = board.changeCount
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { if self.kept?.change == change { self.restoreClipboard() } }
    }

    private func restoreClipboard() {
        let board = NSPasteboard.general
        if let kept, kept.change == board.changeCount {
            board.clearContents()
            if !kept.items.isEmpty { board.writeObjects(kept.items) }
        }
        kept = nil
    }

    // MARK: the bar

    private func fail(_ reason: String) {
        state = .idle
        (why, words) = (reason, "")
        set(.failed)
    }

    private func set(_ new: Mode) {
        (mode, since) = (new, Date())
        if timer == nil {
            let timer = Timer(timeInterval: 1.0 / 40, repeats: true) { [weak self] _ in self?.frame() }
            RunLoop.main.add(timer, forMode: .common)
            self.timer = timer
        }
    }

    private var crossShown: Bool { [.opening, .listening, .working].contains(mode) }

    private func frame() {
        let t = Float(-since.timeIntervalSinceNow)
        var leaving = false
        switch mode {
        case .opening: leaving = state == .idle && t > 20  // shown only to be placed
        case .done: leaving = t > (words.isEmpty ? 0.4 : 1.3)
        case .failed: leaving = t > 2.2
        default: break
        }
        if bar.1.dragging { leaving = false }
        show = min(max(show + (leaving ? -0.16 : 0.2), 0), 1)
        if leaving, show == 0 {
            timer?.invalidate()
            timer = nil
            bar.0.orderOut(nil)
            line.0.orderOut(nil)
            return
        }
        level += (loud - level) * (loud > level ? 0.5 : 0.18)
        if state == .recording {
            seconds = UInt32(-started.timeIntervalSinceNow)
            if seconds >= 300 { release() }
        }
        let screen = NSScreen.main ?? NSScreen.screens[0]
        if !bar.1.dragging { bar.0.setFrameOrigin(origin(screen.visibleFrame)) }
        let scale = bar.0.screen?.backingScaleFactor ?? screen.backingScaleFactor
        let inside = bar.0.frame, mouse = NSEvent.mouseLocation
        let cross: Int32 = !crossShown ? -1 : sealo_on_cross(Float(mouse.x - inside.minX), Float(inside.maxY - mouse.y)) ? 1 : 0
        let (kind, reason, loudness, time) = (mode.rawValue, why, level, seconds)
        bar.1.image = picture(barSize, scale) { sealo_bar($0, $1, $2, Float(scale), kind, reason, t, loudness, time, cross) }
        bar.0.alphaValue = show
        if !bar.0.isVisible { bar.0.orderFrontRegardless() }
        if words.isEmpty {
            line.0.orderOut(nil)
            drawnWords = ""
        } else {
            if words != drawnWords {
                line.1.image = picture(lineSize, scale) { sealo_line($0, $1, $2, Float(scale), words) }
                drawnWords = words
            }
            let below = inside.maxY - 74 - lineSize.height
            let y = below < screen.visibleFrame.minY ? inside.maxY - 12 : below
            line.0.setFrameOrigin(NSPoint(x: inside.midX - lineSize.width / 2, y: y))
            line.0.alphaValue = show
            if !line.0.isVisible { line.0.orderFrontRegardless() }
        }
    }

    /// Where the bar goes: `area` is the screen without menu bar and Dock.
    private func origin(_ area: NSRect) -> NSPoint {
        var (x, y): (Int32, Int32) = (0, 0)
        if sealo_place(&x, &y) {
            let place = NSPoint(x: CGFloat(x), y: CGFloat(y))
            let middle = NSPoint(x: place.x + barSize.width / 2, y: place.y + barSize.height / 2)
            if NSScreen.screens.contains(where: { $0.frame.contains(middle) }) { return place }
        }
        let slide = pow(1 - show, 2) * 16
        let bottom = area.minY + (sealo_flag(2) ? 44 : 10) - slide
        return NSPoint(x: area.midX - barSize.width / 2, y: sealo_flag(1) ? area.maxY - barSize.height - 6 + slide : bottom)
    }

    private func dropped() {
        let at = bar.0.frame.origin
        sealo_set_place(Int32(at.x), Int32(at.y))
        page?.needsDisplay = true
        if state == .idle, mode == .opening { set(.done) }
    }

    // MARK: the menu bar

    private func look() {
        let image = picture(NSSize(width: 18, height: 18), 2) { px, w, _ in sealo_icon(px, w) }
        status?.button?.image = image.map { NSImage(cgImage: $0, size: NSSize(width: 18, height: 18)) }
        status?.button?.alphaValue = paused ? 0.4 : 1
        status?.button?.toolTip = paused ? t("Sealo (đang tắt)", "Sealo (paused)") : "Sealo · " + take(sealo_get(0))
        window?.appearance = NSAppearance(named: sealo_flag(5) ? .darkAqua : .aqua)
        let (ground, ink) = (color(0), color(1))
        for field in fields { (field.textColor, field.backgroundColor) = (ink, ground) }
        if let text = area?.documentView as? NSTextView { (text.textColor, text.backgroundColor, text.insertionPointColor) = (ink, ground, ink) }
    }

    private func color(_ which: Int32) -> NSColor {
        let c = sealo_color(which)
        return NSColor(srgbRed: CGFloat(c >> 16 & 255) / 255, green: CGFloat(c >> 8 & 255) / 255, blue: CGFloat(c & 255) / 255, alpha: 1)
    }

    @objc private func statusClicked() {
        guard NSApp.currentEvent?.type == .rightMouseUp else { return openSettings() }
        let menu = NSMenu()
        menu.addItem(withTitle: paused ? t("Bật lại", "Resume") : t("Tạm tắt", "Pause"), action: #selector(pause), keyEquivalent: "").target = self
        menu.addItem(withTitle: t("Cài đặt và từ điển…", "Settings and dictionary…"), action: #selector(openSettings), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: t("Thoát", "Quit"), action: #selector(NSApplication.terminate), keyEquivalent: "")
        status?.menu = menu
        status?.button?.performClick(nil)
        status?.menu = nil
    }

    @objc private func pause() {
        paused.toggle()
        held = false
        look()
    }

    // MARK: the settings

    private func tell(_ note: String) {
        sealo_set(0, note)
        page?.needsDisplay = true
    }

    @objc func openSettings() {
        if window == nil {
            let new = NSWindow(contentRect: NSRect(origin: .zero, size: pageSize), styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView], backing: .buffered, defer: false)
            new.title = "Sealo"
            new.isReleasedWhenClosed = false
            new.delegate = self
            new.styleMask.remove(.fullSizeContentView)
            let view = PageView(frame: NSRect(origin: .zero, size: pageSize))
            view.onClick = { [weak self] in self?.todo($0) }
            view.atLogin = { SMAppService.mainApp.status == .enabled }
            new.contentView = view
            for _ in 0..<3 {
                let field = NSTextField(frame: .zero)
                field.isBordered = false
                field.focusRingType = .none
                field.font = .systemFont(ofSize: 13.5)
                field.cell?.isScrollable = true
                field.delegate = self
                fields.append(field)
                view.addSubview(field)
            }
            let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 400, height: 260))
            scroll.hasVerticalScroller = true
            scroll.drawsBackground = false
            scroll.borderType = .noBorder
            let text = NSTextView(frame: scroll.bounds)
            text.autoresizingMask = .width
            text.isRichText = false
            text.allowsUndo = true
            text.font = .systemFont(ofSize: 13.5)
            text.isAutomaticQuoteSubstitutionEnabled = false
            text.isAutomaticDashSubstitutionEnabled = false
            text.isAutomaticTextReplacementEnabled = false
            text.isAutomaticSpellingCorrectionEnabled = false
            scroll.documentView = text
            view.addSubview(scroll)
            (window, page, area) = (new, view, scroll)
            new.center()
        }
        look()
        placeBoxes()
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    func windowWillClose(_ note: Notification) {
        _ = sealo_set_key(0, 0, true)
        NSApp.setActivationPolicy(.accessory)
    }

    private func placeBoxes() {
        for i in 0..<4 {
            var r = [Float](repeating: 0, count: 4)
            let shown = sealo_box(Int32(i), &r)
            let box = NSRect(x: CGFloat(r[0]), y: CGFloat(r[1]), width: CGFloat(r[2]), height: CGFloat(r[3]))
            let view: NSView? = i < 3 ? fields[i] : area
            view?.isHidden = !shown
            view?.frame = i < 3 ? NSRect(x: box.minX + 6, y: box.midY - 9, width: box.width - 12, height: 18) : box.insetBy(dx: 5, dy: 6)
        }
        page?.needsDisplay = true
    }

    private func fill() {
        (fields[0].stringValue, fields[1].stringValue) = (take(sealo_get(2)), take(sealo_get(3)))
    }

    /// What a click on the page leaves to do here.
    private func todo(_ what: Int32) {
        switch Int(what) {
        case TODO_KEY: seen = 0
        case TODO_MIC: chooseMicrophone()
        case TODO_PLACE:
            if state == .idle {
                words = ""
                set(.opening)
            }
        case TODO_LOGIN:
            let service = SMAppService.mainApp
            do { if service.status == .enabled { try service.unregister() } else { try service.register() } } catch { tell(error.localizedDescription) }
        case TODO_DOWNLOAD: download()
        case TODO_ADD: if sealo_add(fields[0].stringValue, fields[1].stringValue) { fill() }
        case TODO_FILL: fill()
        case TODO_BULK: (area?.documentView as? NSTextView)?.string = take(sealo_get(4))
        case TODO_SAVE_BULK: _ = sealo_save_all((area?.documentView as? NSTextView)?.string ?? "")
        default: break
        }
        look()
        placeBoxes()
        if Int(what) == TODO_FILL, !fields[1].stringValue.isEmpty { window?.makeFirstResponder(fields[1]) }
        if Int(what) == TODO_BULK { window?.makeFirstResponder(area?.documentView) }
    }

    func controlTextDidChange(_ note: Notification) {
        if note.object as? NSTextField === fields[2] {
            sealo_set(2, fields[2].stringValue)
            page?.needsDisplay = true
        }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
        if command == #selector(NSResponder.insertNewline), control !== fields[2] {
            todo(Int32(TODO_ADD))
            window?.makeFirstResponder(fields[0])
            return true
        }
        return false
    }

    private func chooseMicrophone() {
        let (menu, now) = (NSMenu(), take(sealo_get(1)))
        for name in [""] + Recorder.microphones().map(\.localizedName) {
            let item = NSMenuItem(title: name.isEmpty ? t("Mặc định của máy", "System default") : name, action: #selector(microphone(_:)), keyEquivalent: "")
            (item.target, item.representedObject, item.state) = (self, name, name == now ? .on : .off)
            menu.addItem(item)
        }
        if let page, let event = NSApp.currentEvent { NSMenu.popUpContextMenu(menu, with: event, for: page) }
    }

    @objc private func microphone(_ item: NSMenuItem) {
        sealo_set(1, item.representedObject as? String ?? "")
        page?.needsDisplay = true
    }

    private func download() {
        DispatchQueue.global(qos: .userInitiated).async {
            let problem = sealo_download { DispatchQueue.main.async { App.shared.page?.needsDisplay = true } }
            let why = problem == nil ? "" : take(problem)
            DispatchQueue.main.async {
                let done = t("Xong! Đặt con trỏ vào chỗ muốn gõ rồi dùng phím", "Done! Put the cursor anywhere and use") + " \(take(sealo_get(0)))."
                self.tell(why.isEmpty ? done : why)
            }
        }
    }

    // MARK: pictures for the build machine

    /// `Sealo --shot FOLDER`: every page and bar as PNG files.
    func shoot(_ folder: String) {
        func save(_ image: CGImage?, _ name: String) {
            guard let image else { return print("no picture for", name) }
            try? NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: folder).appendingPathComponent(name + ".png"))
        }
        for mode in 0..<5 {
            save(picture(barSize, 2) { sealo_bar($0, $1, $2, 2, Int32(mode), "Không nghe thấy gì", 7.93, 0.7, 7, 0) }, "bar-\(mode)")
        }
        save(picture(lineSize, 2) { sealo_line($0, $1, $2, 2, "Xin chào, tôi đang nói thử trên máy Mac") }, "line")
        openSettings()
        for i in 0..<5 {
            sealo_show_page(Int32(i))
            placeBoxes()
            guard let page, let rep = page.bitmapImageRepForCachingDisplay(in: page.bounds) else { continue }
            page.cacheDisplay(in: page.bounds, to: rep)
            save(rep.cgImage, "page-\(i)")
        }
        print("microphones:", Recorder.microphones().map(\.localizedName), "key:", take(sealo_get(0)))
    }
}

let arguments = CommandLine.arguments
let files = FileManager.default
let library = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Sealo")
let programs = Bundle.main.executableURL!.deletingLastPathComponent()
sealo_start(library.path, programs.path, Locale.preferredLanguages.first?.hasPrefix("vi") ?? false, drawSymbol)
let application = NSApplication.shared
application.setActivationPolicy(.accessory)
if arguments.count == 3, arguments[1] == "--shot" {
    App.shared.shoot(arguments[2])
} else {
    application.delegate = App.shared
    application.run()
}
