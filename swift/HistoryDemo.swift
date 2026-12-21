import AppKit

@_cdecl("fs_history_window_shot_after")
public func historyShot(_ raw: UnsafeMutableRawPointer, _ path: UnsafePointer<CChar>, _ seconds: Double) {
    #if FS_WHATS_DEMO
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let url = URL(fileURLWithPath: String(cString: path))
    DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak host] in
        typealias Capture = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
        guard let window = host?.window,
              let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage") else { return }
        let capture = unsafeBitCast(symbol, to: Capture.self)
        guard let image = capture(.null, 8, UInt32(window.windowNumber), 1)?.takeRetainedValue() else { return }
        let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
        try? data?.write(to: url, options: .atomic)
    }
    #endif
}

#if FS_WHATS_DEMO
extension HistoryController {
    func startProbe() {
        driving = true
        guard let mode = ProcessInfo.processInfo.environment["FS_WHATS_NATIVE_HISTORY_TEST"] else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
            guard let self, let window = self.scroll.window else { return }
            switch mode {
            case "scroll":
                self.step(140)
            case "resize":
                let size = window.contentLayoutRect.size
                window.setContentSize(NSSize(width: size.width - 140, height: size.height))
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak window] in window?.setContentSize(size) }
                DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in
                    if let self { NSLog("history: resize bottom=%d", Int(self.state.at_bottom)) }
                }
            case "motion", "note":
                // Locate the real movie by its attachment, independent of scroll position.
                guard let doc = self.text.document else { return }
                doc.enumerateAttribute(.attachment, in: NSRange(location: 0, length: doc.length)) { value, range, stop in
                    guard let card = (value as? NSTextAttachment)?.attachmentCell as? HistoryMedia,
                          card.kind == (mode == "note" ? .note : .video) else { return }
                    stop.pointee = true
                    self.jump(self.text.lineY(range.location) - 80)
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self, weak card] in
                        guard let self, let card, self.text.visibleCards.contains(card) else { return }
                        let point = NSPoint(x: card.rect.midX, y: card.rect.midY)
                        guard let click = NSEvent.mouseEvent(with: .leftMouseDown,
                            location: self.text.convert(point, to: nil), modifierFlags: [], timestamp: 0,
                            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
                        else { return }
                        self.text.mouseDown(with: click)
                        self.verifyPlayback(click, attempts: 40)
                    }
                }
            case "viewer", "viewer-back":
                // Exercise the same hit testing and Rust routing as a real click.
                guard let card = self.text.visibleCards.first(where: { $0.kind == .photo }) else { return }
                let point = NSPoint(x: card.rect.midX, y: card.rect.midY)
                if let click = NSEvent.mouseEvent(with: .leftMouseDown,
                    location: self.text.convert(point, to: nil), modifierFlags: [], timestamp: 0,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1) {
                    self.text.mouseDown(with: click)
                    if mode == "viewer-back" {
                        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak window] in
                            guard let window, let viewer = window.firstResponder as? PhotoViewer,
                                  let escape = NSEvent.keyEvent(with: .keyDown, location: .zero,
                                    modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber,
                                    context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
                                    isARepeat: false, keyCode: 53) else {
                                NSLog("history: photo did not take focus")
                                return
                            }
                            viewer.keyDown(with: escape)
                            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak viewer] in
                                NSLog("history: viewer dismissed=%d", viewer?.window == nil ? 1 : 0)
                            }
                        }
                    }
                }
            case "menu":
                let rect = self.text.visibleRect
                for y in stride(from: rect.maxY - 40, through: rect.minY, by: -8) {
                    for x in [CGFloat(120), rect.width - 120] {
                        if let (key, _, _) = self.text.hit(NSPoint(x: x, y: y)) {
                            self.text.notify?(9, Int64(bitPattern: key))
                            return
                        }
                    }
                }
            default: break
            }
        }
    }

    private func verifyPlayback(_ click: NSEvent, attempts: Int) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            guard let self else { return }
            let movie = self.text.movie
            if attempts > 0 && (movie.image == nil || movie.progress < 0.04) {
                self.verifyPlayback(click, attempts: attempts - 1)
                return
            }
            NSLog("history: inline visible=%d frame=%d playing=%d progress=%.3f",
                  self.text.videoVisible ? 1 : 0, movie.image == nil ? 0 : 1,
                  movie.playing ? 1 : 0, movie.progress)
            if movie.playing { self.text.mouseDown(with: click) }
        }
    }

    private func step(_ count: Int) {
        guard count > 0, scroll.window != nil else {
            NSLog("history: scroll done rows=%lld offset=%.1f bottom=%d", state.messages, offset, Int(state.at_bottom))
            return
        }
        jump(offset - 1200)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.06) { [weak self] in self?.step(count - 1) }
    }
}
#endif
