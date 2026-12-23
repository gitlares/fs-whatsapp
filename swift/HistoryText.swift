import AppKit
import CoreText

// One shared set of fonts per choice. Only selecting Inter loads its
// resource. The system font remains the default for the rest of the app.
final class HistoryFonts {
    static let system = HistoryFonts()
    static let inter: HistoryFonts = {
        if let url = Bundle.main.url(forResource: "InterVariable", withExtension: "ttf") {
            CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        }
        if let variable = NSFont(name: "InterVariable", size: 13.5) {
            return HistoryFonts(.variable(variable.fontDescriptor))
        }
        if NSFont(name: "Inter-Regular", size: 13.5) != nil { return HistoryFonts(.installed) }
        return HistoryFonts.system
    }()

    private enum Family { case variable(NSFontDescriptor), installed }
    private let family: Family?
    private struct Key: Hashable { let size, weight: CGFloat }
    private var faces: [Key: NSFont] = [:]

    private init(_ family: Family? = nil) { self.family = family }

    func font(ofSize size: CGFloat, weight: NSFont.Weight = .regular) -> NSFont {
        guard let family else { return NSFont.systemFont(ofSize: size, weight: weight) }
        let key = Key(size: size, weight: weight.rawValue)
        if let existing = faces[key] { return existing }
        let selected: NSFont?
        if case let .variable(base) = family {
            let axis = weight == .bold ? 700 : weight == .semibold ? 600 : weight == .medium ? 500 : 400
            // OpenType 'wght' variation axis.
            let face = base.addingAttributes([.variation: [NSNumber(value: 0x77676874): NSNumber(value: axis)]])
            selected = NSFont(descriptor: face, size: size)
        } else {
            let style = weight == .bold ? "Bold" : weight == .semibold ? "SemiBold" : weight == .medium ? "Medium" : "Regular"
            selected = NSFont(name: "Inter-" + style, size: size)
        }
        let font = selected ?? NSFont.systemFont(ofSize: size, weight: weight)
        faces[key] = font
        return font
    }
}

extension FSHStr {
    // Newlines embedded in a message or a quoted preview are not row boundaries.
    var inline: String {
        let value = string
        guard value.contains(where: { $0.isNewline }) else { return value }
        return String(value.map { $0.isNewline ? "\u{2028}" : $0 })
    }

    var string: String {
        guard let ptr else { return "" }
        return String(decoding: UnsafeBufferPointer(start: ptr, count: len), as: UTF8.self)
    }
}

typealias HistoryRGBA = (UInt8, UInt8, UInt8, UInt8)

func historyColor(_ c: HistoryRGBA) -> NSColor {
    NSColor(srgbRed: CGFloat(c.0) / 255, green: CGFloat(c.1) / 255,
            blue: CGFloat(c.2) / 255, alpha: CGFloat(c.3) / 255)
}

private extension NSAttributedString.Key {
    static let sharedOffset = Self("FSHSharedOffset")
    static let selectableMessage = Self("FSHSelectable")
    static let sticker = Self("FSHSticker")
    static let continuesRun = Self("FSHContinuesRun")
    static let reaction = Self("FSHReaction")
    static let call = Self("FSHCall")
    static let rowKey = Self("FSHKey")
    static let rowKind = Self("FSHKind")
    static let copyHeader = Self("FSHHeader")
    static let messageBody = Self("FSHBody")
}

// One TextKit 1 document for the bounded window Rust supplies. Each row owns
// one paragraph, including the newline. Line separators stay inside the row.
final class HistoryText: NSTextView {
    var notify: FSHNotify?
    private(set) var selecting = false
    private(set) var blocked = false
    private var accent = NSColor.controlAccentColor
    private var press: (key: UInt64, shift: Bool)?
    private var sweepTo: UInt64?
    private var selectedKeys = Set<UInt64>()
    private var checks = [UInt64: NSButton]()
    private(set) var cursor: UInt64 = 0

    // Event 42 carries semantic steps. Rust resolves the current chat,
    // album boundaries and requests for older history.
    func navigation(_ event: NSEvent) -> Int64? {
        guard !blocked else { return nil }
        let mods = event.modifierFlags.intersection([.control, .command, .option, .shift])
        if mods == .control && event.charactersIgnoringModifiers == "2" { return 0 }
        guard cursor != 0, mods.isEmpty else { return nil }
        switch event.keyCode {
        case 126: return 1  // Up
        case 125: return 2  // Down
        case 115: return 3  // Home
        case 119: return 4  // End
        case 116: return 5  // Page Up
        case 121: return 6  // Page Down
        default: return nil
        }
    }

    func focusMessage(_ key: UInt64) {
        let next = albumParents[key] ?? key
        guard cursor != next else { return }
        cursor = next
        setNeedsDisplay(visibleRect)
        guard next != 0, window?.isKeyWindow == true, NSWorkspace.shared.isVoiceOverEnabled,
              let start = start(of: next) else { return }
        let row = document.mutableString.paragraphRange(for: NSRange(location: start, length: 0))
        let header = document.attribute(.copyHeader, at: start, effectiveRange: nil) as? String ?? ""
        let body = document.mutableString.substring(with: row).replacingOccurrences(of: "\u{fffc}", with: "")
        NSAccessibility.post(element: self, notification: .announcementRequested, userInfo: [
            .announcement: header + body, .priority: NSAccessibilityPriorityLevel.high.rawValue
        ])
    }

    var cursorRect: NSRect? {
        guard cursor != 0, let start = start(of: cursor) else { return nil }
        let row = document.mutableString.paragraphRange(for: NSRange(location: start, length: 0))
        return bubble(row, kind: kind(at: start))
    }

    private var highlighted: UInt64?
    private var flashID: UInt64 = 0

    func flash(_ key: UInt64) {
        highlighted = albumParents[key] ?? key
        setNeedsDisplay(visibleRect)
        flashID &+= 1
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self, flashID] in
            guard let self, self.flashID == flashID else { return }
            self.highlighted = nil
            self.setNeedsDisplay(self.visibleRect)
        }
    }

    func interaction(_ frame: FSHFrame) -> Bool {
        let modeChanged = selecting != (frame.selecting != 0)
        let keys = Set(UnsafeBufferPointer(start: frame.selected, count: frame.selected_count))
        let disabled = frame.blocked != 0
        guard modeChanged || selectedKeys != keys || blocked != disabled else { return false }
        if modeChanged || disabled {
            press = nil
            sweepTo = nil
        }
        selecting = frame.selecting != 0
        selectedKeys = keys
        blocked = disabled
        if selecting || blocked {
            hideHover()
            stopMotion()
            if let window, window.firstResponder === self { window.makeFirstResponder(nil) }
        }
        if modeChanged { setSelectedRange(NSRange(location: 0, length: 0)) }
        setNeedsDisplay(visibleRect)
        return modeChanged
    }

    @objc private func toggleRow(_ sender: NSButton) {
        guard selecting, !blocked, let id = sender.identifier?.rawValue, let key = UInt64(id),
              checks[key] === sender else { return }
        notify?(NSApp.currentEvent?.modifierFlags.contains(.shift) == true ? 30 : 29, Int64(bitPattern: key))
    }

    // Only visible rows need controls. Rust owns the complete set, including
    // messages outside the TextKit window and the anchor for Shift-click.
    private var hasCarousels = false
    private var strips = [UInt64: HistoryStrip]()

    func refreshCarousels() {
        guard hasCarousels || !strips.isEmpty else { return }
        var stale = Set(strips.keys)
        defer { for key in stale { strips.removeValue(forKey: key)?.retire() } }
        guard hasCarousels, !visibleRect.isEmpty, document.length > 0 else { return }
        let local = visibleRect.offsetBy(dx: -textContainerOrigin.x, dy: -textContainerOrigin.y)
        let glyphs = layout.glyphRange(forBoundingRect: local, in: textContainer!)
        let range = layout.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        document.enumerateAttribute(.attachment, in: range) { value, part, _ in
            guard let cell = (value as? NSTextAttachment)?.attachmentCell as? HistoryCarousel else { return }
            let frame = self.attachmentFrame(cell, at: part.location)
            guard frame.intersects(self.visibleRect) else { return }
            stale.remove(cell.key)
            if let old = self.strips[cell.key], old.cell === cell {
                if old.frame != frame { old.place(frame) }
            } else {
                self.strips.removeValue(forKey: cell.key)?.retire()
                let strip = HistoryStrip(cell, history: self)
                self.strips[cell.key] = strip
                self.addSubview(strip)
                strip.place(frame)
            }
        }
    }

    private var hasChoices = false
    private var choiceButtons = [ObjectIdentifier: HistoryChoiceButton]()

    @objc private func choose(_ sender: HistoryChoiceButton) {
        guard !selecting, !blocked, sender.isEnabled, sender.superview === self else { return }
        notify?(Int32(sender.tag), Int64(bitPattern: sender.key))
    }

    func refreshChoices() {
        guard hasChoices || !choiceButtons.isEmpty else { return }
        var stale = Set(choiceButtons.keys)
        defer {
            for id in stale { choiceButtons.removeValue(forKey: id)?.removeFromSuperview() }
        }
        guard hasChoices, !selecting, !blocked, !visibleRect.isEmpty, document.length > 0 else { return }
        let local = visibleRect.offsetBy(dx: -textContainerOrigin.x, dy: -textContainerOrigin.y)
        let glyphs = layout.glyphRange(forBoundingRect: local, in: textContainer!)
        let range = layout.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        func mount(_ cell: AnyObject, _ key: UInt64, _ code: Int32, _ frame: NSRect) -> HistoryChoiceButton {
            let id = ObjectIdentifier(cell)
            stale.remove(id)
            let button: HistoryChoiceButton
            if let existing = self.choiceButtons[id] {
                button = existing
            } else {
                button = HistoryChoiceButton(frame: .zero)
                button.isBordered = false
                button.target = self
                button.action = #selector(choose(_:))
                self.choiceButtons[id] = button
                self.addSubview(button)
            }
            button.frame = frame
            button.key = key
            button.tag = Int(code)
            return button
        }
        document.enumerateAttribute(.attachment, in: range) { value, part, _ in
            guard let attachment = (value as? NSTextAttachment)?.attachmentCell else { return }
            if let card = attachment as? HistorySharedCard {
                let origin = self.attachmentFrame(card, at: part.location).origin
                for action in card.actions {
                    let box = action.frame.offsetBy(dx: origin.x, dy: origin.y)
                    guard box.intersects(self.visibleRect) else { continue }
                    let button = mount(action, self.key(at: part.location), action.code, box)
                    button.setAccessibilityLabel(action.label.string)
                }
                return
            }
            guard let cell = (value as? NSTextAttachment)?.attachmentCell as? HistoryChoice,
                  cell.code != 0 else { return }
            let frame = self.attachmentFrame(cell, at: part.location)
            guard frame.intersects(self.visibleRect) else { return }
            let key = self.key(at: part.location)
            if cell.code == 36 {
                if !cell.requested {
                    cell.requested = true
                    self.notify?(36, Int64(bitPattern: key))
                }
                return
            }
            let button = mount(cell, key, cell.code, frame.insetBy(dx: -7, dy: 0))
            button.isEnabled = cell.available
            button.toolTip = cell.hint.isEmpty ? nil : cell.hint
            button.setAccessibilityRole(cell.kind == 2 ? .checkBox : .button)
            button.setAccessibilityLabel([cell.label.string, cell.tally.string].filter { !$0.isEmpty }.joined(separator: ", "))
            button.setAccessibilityHelp(button.toolTip)
            button.state = cell.selected ? .on : .off
        }
    }

    func refreshChecks() {
        guard selecting || !checks.isEmpty else { return }
        var stale = Set(checks.keys)
        if selecting, !visibleRect.isEmpty, document.length > 0 {
            let local = visibleRect.offsetBy(dx: -textContainerOrigin.x, dy: -textContainerOrigin.y)
            let glyphs = layout.glyphRange(forBoundingRect: local, in: textContainer!)
            paragraphs(in: layout.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)) { row, kind in
                guard document.attribute(.selectableMessage, at: row.location, effectiveRange: nil) != nil else { return }
                let id = key(at: row.location)
                stale.remove(id)
                let button: NSButton
                if let old = checks[id] {
                    button = old
                } else {
                    button = historyButton("square", "Seleccionar mensaje", target: self, action: #selector(toggleRow), tag: 0)
                    button.setButtonType(.toggle)
                    button.alternateImage = NSImage(systemSymbolName: "checkmark.square.fill", accessibilityDescription: nil)
                    button.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 16, weight: .medium)
                    button.setAccessibilityRole(.checkBox)
                    button.identifier = NSUserInterfaceItemIdentifier(String(id))
                    button.setAccessibilityLabel("Seleccionar mensaje")
                    button.setFrameSize(NSSize(width: 24, height: 24))
                    checks[id] = button
                    addSubview(button)
                }
                button.contentTintColor = selectedKeys.contains(id) ? accent : NSColor.secondaryLabelColor
                button.isEnabled = !blocked
                button.state = selectedKeys.contains(id) ? .on : .off
                let y = bubble(row, kind: kind).midY - button.frame.height / 2
                button.setFrameOrigin(NSPoint(x: 14, y: y.rounded()))
            }
        }
        for id in stale { checks.removeValue(forKey: id)?.removeFromSuperview() }
    }

    var autoDownload = false
    var visibleCards = Set<HistoryMedia>()
    let movie = HistoryMovie()
    private var albumParents = [UInt64: UInt64]()
    var videoVisible: Bool {
        movie.key != 0 && visibleCards.contains { $0.key == movie.key && $0.rect.intersects(visibleRect) }
    }

    func showMovie(_ frame: FSHMovie) {
        let previous = movie.key
        guard movie.update(frame) else { return }
        for cell in visibleCards where cell.key == previous || cell.key == movie.key {
            setNeedsDisplay(cell.rect)
        }
    }
    var previewReady: ((NSRect) -> Void)?
    private(set) var motionKey: UInt64 = 0
    private(set) var elapsed: UInt32 = 0
    private(set) var audioKey: UInt64 = 0
    private(set) var progress: Float = 0
    private(set) var speed: Float = 1
    private(set) var playing = false

    func discardCards(all: Bool = false) {
        if all {
            showMovie(FSHMovie())
            for strip in strips.values { strip.retire() }
            strips.removeAll()
        }
        for cell in visibleCards where all || !cell.rect.intersects(visibleRect) {
            visibleCards.remove(cell)
            cell.releasePreview()
        }
    }

    func playback(_ f: FSHFrame) {
        elapsed = f.elapsed
        if motionKey != f.motion_key {
            for cell in visibleCards where cell.key == motionKey || cell.key == f.motion_key {
                setNeedsDisplay(cell.rect)
            }
            motionKey = f.motion_key
        }
        guard audioKey != f.audio_key || progress != f.progress || speed != f.speed || playing != (f.playing != 0) else { return }
        audioKey = f.audio_key
        progress = f.progress
        speed = f.speed
        playing = f.playing != 0
        for cell in visibleCards where cell.kind == .audio || cell.kind == .sticker { setNeedsDisplay(cell.rect) }
    }
    private var fills: [NSColor] = [.white, .green, .gray]
    private var ink = NSColor.labelColor
    private var tracking: NSTrackingArea?
    private var hover: NSView?
    private var hoverKey: UInt64 = 0
    private weak var forwardControl: NSView?
    private var styles: [Int: NSParagraphStyle] = [:]
    var fonts = HistoryFonts.system
    private var bodyFont: NSFont { fonts.font(ofSize: 13.5) }
    private var timeFont: NSFont { fonts.font(ofSize: 10.5) }
    private let centered: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.alignment = .center
        p.paragraphSpacingBefore = 22
        p.paragraphSpacing = 4
        return p
    }()

    // NSTextView does not own an externally supplied TextKit stack.
    private(set) var document: NSTextStorage!
    var layout: NSLayoutManager { layoutManager! }
    private var all: NSRange { NSRange(location: 0, length: document.length) }
    override var isOpaque: Bool { false }

    convenience init() {
        let storage = NSTextStorage()
        let manager = NSLayoutManager()
        manager.allowsNonContiguousLayout = false
        storage.addLayoutManager(manager)
        let container = NSTextContainer(size: NSSize(width: 400, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        container.lineFragmentPadding = 0
        manager.addTextContainer(container)
        self.init(frame: NSRect(x: 0, y: 0, width: 400, height: 100), textContainer: container)
        document = storage
        isEditable = false
        isSelectable = true
        isRichText = true
        drawsBackground = false
        textContainerInset = NSSize(width: 0, height: 12)
        isVerticallyResizable = true
        isHorizontallyResizable = false
        autoresizingMask = .width
        minSize = .zero
        maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        usesFontPanel = false
        allowsUndo = false
        isAutomaticLinkDetectionEnabled = false
        displaysLinkToolTips = false
        linkTextAttributes = [.cursor: NSCursor.pointingHand]
    }

    private func style(_ paragraph: NSAttributedString, outgoing: Bool) -> NSParagraphStyle {
        var limit = max(1, min(floor(bounds.width * 0.65), 560) - 26)
        var minimum: CGFloat = 0
        if hasChoices || hasCarousels {
            paragraph.enumerateAttribute(.attachment, in: NSRange(location: 0, length: paragraph.length)) { value, _, stop in
                if let cell = (value as? NSTextAttachment)?.attachmentCell as? HistoryCarousel {
                    limit = cell.cellSize().width + 1
                    stop.pointee = true
                } else if let card = (value as? NSTextAttachment)?.attachmentCell as? HistorySharedCard {
                    // TextKit can measure a tab after an attachment as narrower
                    // than its cell. Keep the full card inside the bubble.
                    minimum = card.cellSize().width + 1
                    stop.pointee = true
                } else if (value as? NSTextAttachment)?.attachmentCell is HistoryChoice {
                    limit = min(limit, 321)
                    stop.pointee = true
                }
            }
        }
        let box = paragraph.boundingRect(with: NSSize(width: limit, height: CGFloat.greatestFiniteMagnitude),
                                         options: [.usesLineFragmentOrigin, .usesFontLeading])
        let tight = min(max(minimum, ceil(box.width) + 1), limit)
        let key = Int(tight) * 2 + (outgoing ? 1 : 0)
        if let cached = styles[key] { return cached }
        let p = NSMutableParagraphStyle()
        p.paragraphSpacingBefore = 19
        p.lineBreakMode = .byWordWrapping
        let margin: CGFloat = selecting && !outgoing ? 62 : 30
        let free = max(0, bounds.width - margin - tight)
        p.headIndent = outgoing ? free : margin
        p.firstLineHeadIndent = p.headIndent
        p.tailIndent = outgoing ? -30 : -free
        p.tabStops = [NSTextTab(textAlignment: .right, location: bounds.width + p.tailIndent)]
        styles[key] = p
        return p
    }

    // Keep short conversations just above the composer. TextKit and the
    // attachment hit tests both use this origin, including during resize.
    private var extraTop: CGFloat = 0
    override var textContainerOrigin: NSPoint {
        var point = super.textContainerOrigin
        point.y += extraTop
        return point
    }

    func fitTranscript(height: CGFloat) {
        let used = ceil(layout.usedRect(for: textContainer!).maxY) + 2 * textContainerInset.height
        let padding = max(0, floor(height) - used)
        if extraTop != padding {
            extraTop = padding
            needsDisplay = true
        }
        setFrameSize(NSSize(width: bounds.width, height: used + padding))
    }

    func rewrap() {
        // Layout reuses the attachment cells. Cull after the scroll anchor is restored.
        document.enumerateAttribute(.attachment, in: all) { value, _, _ in
            let cell = (value as? NSTextAttachment)?.attachmentCell
            (cell as? HistoryMedia)?.fit(self.bounds.width)
            (cell as? HistoryPanel)?.fit(self.bounds.width)
            (cell as? HistoryChoice)?.fit(self.bounds.width)
            (cell as? HistorySharedCard)?.fit(self.bounds.width)
            (cell as? HistoryCarousel)?.fit(self.bounds.width)
            (cell as? HistoryAlbum)?.fit(self.bounds.width)
        }
        styles.removeAll(keepingCapacity: true)
        document.beginEditing()
        defer { document.endEditing() }
        paragraphs(in: all) { range, kind in
            guard kind != 2 else { return }
            let part = NSMutableAttributedString(attributedString: document.attributedSubstring(
                from: NSRange(location: range.location, length: range.length - 1)))
            part.removeAttribute(.paragraphStyle, range: NSRange(location: 0, length: part.length))
            document.addAttribute(.paragraphStyle, value: style(part, outgoing: kind == 1), range: range)
        }
    }

    // Rust has already resolved WhatsApp markup, names and link destinations.
    // Appending runs avoids translating UTF-8 offsets into UTF-16 glyph indices.
    private func appendSpan(_ span: FSHSpan, to paragraph: NSMutableAttributedString,
                            dim: NSColor, link: NSColor, accent: NSColor, quoted: Bool = false) {
        let size: CGFloat = quoted ? 12.5 : bodyFont.pointSize
        let mention = span.flags & 16 != 0
        let mono = span.flags & 8 != 0
        var font = mono ? NSFont.monospacedSystemFont(ofSize: size * 0.95, weight: .regular)
                        : fonts.font(ofSize: size, weight: mention || span.flags & 1 != 0 ? .bold : .regular)
        if span.flags & 2 != 0 { font = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask) }
        let color = quoted ? ink.withAlphaComponent(0.85) : span.link != 0 ? link : mention ? accent : span.flags & 32 != 0 ? dim : ink
        var attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        if span.flags & 4 != 0 { attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        if !quoted && span.link != 0 {
            attributes[.link] = String(span.link)
            attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
        }
        paragraph.append(NSAttributedString(string: span.text.inline, attributes: attributes))
    }

    func update(_ f: FSHFrame) {
        hideHover()
        let dim = historyColor(f.dim)
        let link = historyColor(f.link)
        ink = historyColor(f.text)
        accent = historyColor(f.mention)
        fills = [historyColor(f.bubble_in), historyColor(f.bubble_out), historyColor(f.pill)]
        let chunk = NSMutableAttributedString()
        var previous: [UInt64: HistoryMedia] = [:]
        var adopted = Set<HistoryMedia>()
        if f.mode == 1 && f.same_chat != 0 {
            for cell in visibleCards { previous[cell.key] = cell }
        }
        func mediaCell(_ record: FSHMedia, key: UInt64) -> HistoryMedia {
            let cell = HistoryMedia(record, key: key, ink: ink, dim: dim, accent: accent, fonts: fonts)
            if let old = previous.removeValue(forKey: key), cell.adoptPreview(from: old) {
                adopted.insert(cell)
            }
            return cell
        }
        if f.mode == 1 {
            albumParents.removeAll(keepingCapacity: true)
            hasChoices = false
            hasCarousels = false
        }
        let items = UnsafeBufferPointer(start: f.items, count: f.item_count)
        var next = 0
        for (index, item) in items.enumerated() {
            if index < next { continue }
            // Rust verified these rows against the last window. Copy the
            // formatted run once, before replacing the old TextKit document.
            if f.mode == 1, f.same_chat != 0, index == f.reuse_start,
               f.reuse_count > 0, f.reuse_count <= items.count - index,
               let first = start(of: item.key),
               let last = start(of: items[index + f.reuse_count - 1].key), last >= first {
                let end = NSMaxRange(document.mutableString.paragraphRange(for: NSRange(location: last, length: 0)))
                chunk.append(document.attributedSubstring(from: NSRange(location: first, length: end - first)))
                next = index + f.reuse_count
                continue
            }
            let key = NSNumber(value: item.key)
            if item.kind != 0 {
                chunk.append(NSAttributedString(string: item.text.inline + "\n", attributes: [
                    .font: fonts.font(ofSize: 11.5, weight: .semibold),
                    .foregroundColor: historyColor(f.pill_text), .paragraphStyle: centered,
                    .rowKey: key, .rowKind: 2]))
                continue
            }
            let frameless = item.slide_count > 0 || item.media?.pointee.kind == HistoryMedia.Kind.sticker.rawValue ||
                item.media?.pointee.kind == HistoryMedia.Kind.note.rawValue
            let p = NSMutableAttributedString()
            func add(_ value: String, _ font: NSFont, _ color: NSColor) {
                p.append(NSAttributedString(string: value, attributes: [.font: font, .foregroundColor: color]))
            }
            if item.name.len > 0 {
                add(item.name.inline + "\u{2028}", fonts.font(ofSize: 12, weight: .semibold),
                    historyColor(item.name_rgba))
            }
            let choices = UnsafeBufferPointer(start: item.choices, count: item.choice_count)
            let poll = choices.first?.kind == 1
            let shared = choices.first.map { (11...16).contains($0.kind) } ?? false
            func choice(_ record: FSHChoice) {
                hasChoices = true
                let cell = HistoryChoice(record, ink: ink, dim: dim, accent: accent, link: link, fonts: fonts)
                cell.fit(bounds.width)
                let attachment = NSTextAttachment(data: nil, ofType: nil)
                attachment.attachmentCell = cell
                add("\u{2028}", bodyFont, ink)
                p.append(NSAttributedString(attachment: attachment))
            }
            let call = item.flags & 16 != 0
            let hasReactions = item.reactions.len > 0
            func panel(_ kind: HistoryPanel.Kind, body: NSAttributedString = NSAttributedString(string: "")) {
                let cell = HistoryPanel(kind, item: item, frame: f, body: body, fonts: fonts)
                cell.fit(bounds.width)
                let attachment = NSTextAttachment(data: nil, ofType: nil)
                attachment.attachmentCell = cell
                p.append(NSAttributedString(attachment: attachment))
            }
            if item.forwarded.len > 0 {
                let font = NSFontManager.shared.convert(fonts.font(ofSize: 12.5), toHaveTrait: .italicFontMask)
                let config = NSImage.SymbolConfiguration(pointSize: 11, weight: .regular)
                    .applying(.init(paletteColors: [dim]))
                if let icon = NSImage(systemSymbolName: "arrowshape.turn.up.right", accessibilityDescription: nil)?
                        .withSymbolConfiguration(config) {
                    let symbol = NSTextAttachment(data: nil, ofType: nil)
                    symbol.attachmentCell = NSTextAttachmentCell(imageCell: icon)
                    p.append(NSAttributedString(attachment: symbol))
                }
                add("  " + item.forwarded.inline + "\u{2028}", font, dim)
            }
            if item.quote.len > 0 || item.quote_count > 0 {
                let preview = NSMutableAttributedString()
                for span in UnsafeBufferPointer(start: item.quote_spans, count: item.quote_count) {
                    appendSpan(span, to: preview, dim: dim, link: link, accent: accent, quoted: true)
                }
                panel(.quote, body: preview)
                add("\u{2028}", bodyFont, ink)
            }
            var controls: HistoryAlbumControls?
            if let card = item.media {
                let attachment = NSTextAttachment(data: nil, ofType: nil)
                let end = min(items.count, index + max(1, Int(item.album_len)))
                if end > index + 1 {
                    let tiles = items[index..<end].compactMap { row -> HistoryMedia? in
                        guard let m = row.media else { return nil }
                        if row.key != item.key { albumParents[row.key] = item.key }
                        return mediaCell(m.pointee, key: row.key)
                    }
                    let album = HistoryAlbum(tiles, frame: f, fonts: fonts)
                    album.fit(bounds.width)
                    attachment.attachmentCell = album
                    if album.hasActions { controls = HistoryAlbumControls(album) }
                    next = end
                } else {
                    let cell = mediaCell(card.pointee, key: item.key)
                    cell.fit(bounds.width)
                    attachment.attachmentCell = cell
                }
                p.append(NSAttributedString(attachment: attachment))
                add("\u{2028}", bodyFont, ink)
            }
            if call {
                panel(.call)
            } else {
                let bodyStart = p.length
                var card: HistorySharedCard?
                if shared {
                    hasChoices = true
                    let cell = HistorySharedCard(choices, ink: ink, dim: dim, accent: accent, link: link, fonts: fonts)
                    card = cell
                } else if item.span_count == 0 {
                    add(item.text.inline, poll ? fonts.font(ofSize: 14, weight: .semibold) : bodyFont, ink)
                } else {
                    for span in UnsafeBufferPointer(start: item.spans, count: item.span_count) {
                        appendSpan(span, to: p, dim: dim, link: link, accent: accent)
                    }
                }
                p.addAttribute(.messageBody, value: true, range: NSRange(location: bodyStart, length: p.length - bodyStart))
                if let controls {
                    if p.length > bodyStart { add("\u{2028}", bodyFont, ink) }
                    let attachment = NSTextAttachment(data: nil, ofType: nil)
                    attachment.attachmentCell = controls
                    p.append(NSAttributedString(attachment: attachment))
                    add("\u{2028}", bodyFont, ink)
                }
                if poll {
                    for record in choices where record.kind < 4 { choice(record) }
                }
                if !choices.isEmpty && p.length > bodyStart { add("\u{2028}", timeFont, dim) }
                if item.slide_count > 0 {
                    hasCarousels = true
                    let cell = HistoryCarousel(item: item, fill: fills[Int(item.own)], ink: ink,
                                               dim: dim, accent: accent, link: link, fonts: fonts) { slide in
                        let body = NSMutableAttributedString()
                        for span in UnsafeBufferPointer(start: slide.spans, count: slide.span_count) {
                            self.appendSpan(span, to: body, dim: dim, link: link, accent: self.accent)
                        }
                        return body
                    }
                    // A thumbnail finishing its download rebuilds the document.
                    // Preserve the visible card across that replacement.
                    cell.offset = strips[item.key]?.cell.offset ?? 0
                    cell.fit(bounds.width)
                    if p.length > bodyStart { add("\u{2028}", bodyFont, ink) }
                    let attachment = NSTextAttachment(data: nil, ofType: nil)
                    attachment.attachmentCell = cell
                    p.append(NSAttributedString(attachment: attachment))
                    add("\u{2028}", timeFont, dim)
                }
                if !shared && (controls != nil || frameless || !choices.isEmpty) {
                    add("\t", timeFont, dim)
                }
                let footerStart = p.length
                let time = item.footer.string.replacingOccurrences(of: " ", with: "\u{a0}")
                add((item.flags & 2 == 0 ? "  " : "  ★ ") + time, timeFont, dim)
                if item.own != 0, let mark = HistoryTick.mark(item.tick, font: timeFont,
                    color: item.tick == 4 ? .systemBlue : item.tick == 5 ? .systemRed : dim) {
                    add("\u{a0}", timeFont, dim)
                    let at = p.length
                    p.append(NSAttributedString(attachment: mark))
                    p.addAttribute(.font, value: timeFont, range: NSRange(location: at, length: 1))
                }
                if let card {
                    let range = NSRange(location: footerStart, length: p.length - footerStart)
                    card.footer = p.attributedSubstring(from: range)
                    p.deleteCharacters(in: range)
                    card.fit(bounds.width)
                    let attachment = NSTextAttachment(data: nil, ofType: nil)
                    attachment.attachmentCell = card
                    let offset = p.length
                    p.append(NSAttributedString(attachment: attachment))
                    p.addAttribute(.sharedOffset, value: offset, range: NSRange(location: 0, length: p.length))
                }
            }
            for record in choices where !shared && record.kind >= 4 { choice(record) }
            if hasReactions {
                add("\u{2028}", bodyFont, ink)
                panel(.reactions)
            }
            let wrap = style(p, outgoing: item.own != 0)
            add("\n", bodyFont, ink)
            let range = NSRange(location: 0, length: p.length)
            if item.selectable != 0 { p.addAttribute(.selectableMessage, value: true, range: range) }
            if frameless {
                p.addAttribute(.sticker, value: true, range: range)
            }
            if item.flags & 128 != 0 { p.addAttribute(.continuesRun, value: true, range: range) }
            if call { p.addAttribute(.call, value: true, range: range) }
            if hasReactions { p.addAttribute(.reaction, value: true, range: range) }
            p.addAttributes([.rowKind: Int(item.own), .rowKey: key, .paragraphStyle: wrap,
                             .copyHeader: item.header.string], range: NSRange(location: 0, length: p.length))
            chunk.append(p)
        }
        if f.mode == 1 {
            discardCards(all: true)
            visibleCards = adopted
        }
        switch f.mode {
        case 2:
            document.append(chunk)
            needsDisplay = true // The last visible bubble may have lost its tail.
        case 3: document.insert(chunk, at: 0)
        default:
            setSelectedRange(NSRange(location: 0, length: 0))
            document.setAttributedString(chunk)
        }
    }

    private func paragraphs(in range: NSRange, _ visit: (NSRange, Int) -> Void) {
        let string = document.mutableString
        var at = range.location
        while at < NSMaxRange(range), at < string.length {
            let row = string.paragraphRange(for: NSRange(location: at, length: 0))
            if row.length > 1, let kind = document.attribute(.rowKind, at: at, effectiveRange: nil) as? Int {
                visit(row, kind)
            }
            at = max(at + 1, NSMaxRange(row))
        }
    }

    func key(at index: Int) -> UInt64 {
        guard index < document.length else { return 0 }
        return (document.attribute(.rowKey, at: index, effectiveRange: nil) as? NSNumber)?.uint64Value ?? 0
    }

    func start(of key: UInt64) -> Int? {
        let key = albumParents[key] ?? key
        var result: Int?
        document.enumerateAttribute(.rowKey, in: all) { value, range, stop in
            if (value as? NSNumber)?.uint64Value == key {
                result = range.location
                stop.pointee = true
            }
        }
        return result
    }

    /// Where a message shows its attachment, or one of its carousel's cards.
    /// Nil once it is scrolled out of view. The layout answers even while a
    /// viewer covers the chat and its thumbnails are gone.
    func mediaFrame(_ key: UInt64, card: Int) -> NSRect? {
        guard key != 0, let start = start(of: key), let clip = enclosingScrollView?.contentView else { return nil }
        let row = document.mutableString.paragraphRange(for: NSRange(location: start, length: 0))
        var found: NSRect?
        document.enumerateAttribute(.attachment, in: row) { value, part, stop in
            guard let cell = (value as? NSTextAttachment)?.attachmentCell else { return }
            if card < 0, let media = cell as? HistoryMedia, media.key == key {
                found = self.attachmentFrame(media, at: part.location)
            } else if card < 0, let album = cell as? HistoryAlbum,
                      let tile = album.tiles.firstIndex(where: { $0.key == key }) {
                found = album.tile(tile, in: self.attachmentFrame(album, at: part.location))
            } else if card >= 0, let strip = cell as? HistoryCarousel {
                found = strip.picture(card, in: self.attachmentFrame(strip, at: part.location))
            }
            if found != nil { stop.pointee = true }
        }
        let insets = clip.contentInsets
        var shown = clip.bounds
        shown.origin.y += insets.top
        shown.size.height -= insets.top + insets.bottom
        return found.flatMap { $0.intersects(shown) ? $0 : nil }
    }

    func row(at point: NSPoint) -> NSRange? {
        guard document.length > 0, layout.numberOfGlyphs > 0 else { return nil }
        let local = NSPoint(x: point.x - textContainerOrigin.x, y: max(0, point.y - textContainerOrigin.y))
        let glyph = layout.glyphIndex(for: local, in: textContainer!)
        let index = layout.characterIndexForGlyph(at: min(glyph, layout.numberOfGlyphs - 1))
        return document.mutableString.paragraphRange(for: NSRange(location: min(index, document.length - 1), length: 0))
    }

    func lineY(_ start: Int) -> CGFloat {
        let glyph = layout.glyphIndexForCharacter(at: start)
        return layout.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minY + textContainerOrigin.y
    }

    // Drawing and all mouse actions share exactly the same line fragment bounds.
    private func bubble(_ row: NSRange, kind: Int) -> NSRect {
        let hasReactions = document.attribute(.reaction, at: row.location, effectiveRange: nil) != nil
        let content = NSRange(location: row.location, length: row.length - (hasReactions ? 3 : 1))
        let glyphs = layout.glyphRange(forCharacterRange: content, actualCharacterRange: nil)
        var used = NSRect.null
        layout.enumerateLineFragments(forGlyphRange: glyphs) { _, rect, _, _, _ in used = used.union(rect) }
        var rect = used.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
        // The final glyph can be an attachment. Its drawn bounds, including
        // the rightmost button, must be inside the same padded hit target.
        if let offset = document.attribute(.sharedOffset, at: row.location, effectiveRange: nil) as? Int {
            let at = row.location + offset
            if let card = (document.attribute(.attachment, at: at, effectiveRange: nil) as? NSTextAttachment)?
                .attachmentCell as? HistorySharedCard {
                rect = rect.union(attachmentFrame(card, at: at))
            }
        }
        return rect.insetBy(dx: kind == 2 ? -10 : -13, dy: kind == 2 ? -3 : -8)
    }

    private func kind(at index: Int) -> Int {
        document.attribute(.rowKind, at: index, effectiveRange: nil) as? Int ?? 0
    }

    private func attachmentFrame(_ cell: NSTextAttachmentCellProtocol, at index: Int) -> NSRect {
        let glyph = layout.glyphIndexForCharacter(at: index)
        let line = layout.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        let offset = layout.location(forGlyphAt: glyph)
        let size = cell.cellSize()
        return NSRect(x: textContainerOrigin.x + line.minX + offset.x,
                      y: textContainerOrigin.y + line.minY + offset.y - size.height,
                      width: size.width, height: size.height)
    }

    func panelHit(_ point: NSPoint) -> (UInt64, HistoryPanel.Kind)? {
        guard let row = row(at: point), row.length > 1 else { return nil }
        let rect = bubble(row, kind: kind(at: row.location))
        var found: HistoryPanel.Kind?
        document.enumerateAttribute(.attachment, in: row) { value, part, stop in
            guard let cell = (value as? NSTextAttachment)?.attachmentCell as? HistoryPanel else { return }
            let frame = self.attachmentFrame(cell, at: part.location)
            if cell.panelRect(frame, bubble: rect).contains(point) {
                found = cell.kind
                stop.pointee = true
            }
        }
        return found.map { (key(at: row.location), $0) }
    }

    override func draw(_ dirtyRect: NSRect) {
        let local = dirtyRect.offsetBy(dx: -textContainerOrigin.x, dy: -textContainerOrigin.y)
        let glyphs = layout.glyphRange(forBoundingRect: local.insetBy(dx: 0, dy: -40), in: textContainer!)
        var focused: NSRect?
        paragraphs(in: layout.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)) { row, kind in
            let rect = bubble(row, kind: kind)
            if cursor != 0 && cursor == key(at: row.location) { focused = rect }
            if selecting || highlighted != nil {
                let id = key(at: row.location)
                if selectedKeys.contains(id) || highlighted == id {
                    accent.withAlphaComponent(0.16).setFill()
                    NSRect(x: 0, y: rect.minY, width: bounds.width, height: rect.height).fill()
                }
            }
            guard rect.insetBy(dx: -6, dy: 0).intersects(dirtyRect) else { return }
            guard document.attribute(.sticker, at: row.location, effectiveRange: nil) == nil else { return }
            fills[kind].setFill()
            let radius: CGFloat = kind == 2 ? rect.height / 2 : 16
            NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius).fill()
            // Put the continuation on the new row so appending never edits the previous one.
            let next = NSMaxRange(row)
            if kind != 2 && (next == document.length || document.attribute(.continuesRun, at: next, effectiveRange: nil) == nil) {
                func point(_ x: CGFloat, _ y: CGFloat) -> NSPoint {
                    NSPoint(x: kind == 1 ? rect.maxX + x : rect.minX - x, y: rect.maxY + y)
                }
                let tail = NSBezierPath()
                tail.move(to: point(-1, -15))
                tail.curve(to: point(5, 0), controlPoint1: point(-1, -5), controlPoint2: point(1, -1))
                tail.curve(to: point(-12, -5), controlPoint1: point(-3, 0), controlPoint2: point(-6, 0))
                tail.close()
                tail.fill()
            }
        }
        super.draw(dirtyRect)
        let range = layout.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let fullRows = document.mutableString.paragraphRange(for: range)
        document.enumerateAttribute(.attachment, in: fullRows) { value, part, _ in
            guard let cell = (value as? NSTextAttachment)?.attachmentCell else { return }
            let frame = self.attachmentFrame(cell, at: part.location)
            if let card = cell as? HistoryMedia, frame.intersects(dirtyRect) {
                card.paint(frame, in: self)
            } else if let bar = cell as? HistoryAlbumControls, frame.intersects(dirtyRect) {
                bar.album.paintActions(frame)
            } else if let grid = cell as? HistoryAlbum, frame.intersects(dirtyRect) {
                grid.paint(frame, in: self)
            } else if let card = cell as? HistorySharedCard, frame.intersects(dirtyRect) {
                card.paint(frame)
            } else if let choice = cell as? HistoryChoice {
                choice.paint(frame)
            } else if let panel = cell as? HistoryPanel {
                let row = self.document.mutableString.paragraphRange(for: part)
                let rect = panel.panelRect(frame, bubble: self.bubble(row, kind: self.kind(at: part.location)))
                if rect.intersects(dirtyRect) { panel.paint(rect) }
            }
        }
        if let focused {
            accent.setStroke()
            let ring = NSBezierPath(roundedRect: focused.insetBy(dx: 0.5, dy: 0.5), xRadius: 10, yRadius: 10)
            ring.lineWidth = 1
            ring.stroke()
        }
    }

    override func writeSelection(to board: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool {
        let selected = selectedRange()
        var bodies = [String]()
        var lines = [String]()
        if types.contains(.string) {
            paragraphs(in: selected) { row, _ in
                var body = ""
                document.enumerateAttribute(.messageBody, in: NSIntersectionRange(selected, row)) { flag, part, _ in
                    if flag != nil { body += self.document.mutableString.substring(with: part) }
                }
                guard !body.isEmpty else { return }
                body = body.replacingOccurrences(of: "\u{2028}", with: "\n")
                bodies.append(body)
                let header = document.attribute(.copyHeader, at: row.location, effectiveRange: nil) as? String ?? ""
                lines.append(header + body)
            }
        }
        guard let first = bodies.first else { return super.writeSelection(to: board, types: types) }
        board.declareTypes([.string], owner: nil)
        return board.setString(bodies.count == 1 ? first : lines.joined(separator: "\n"), forType: .string)
    }

    func hit(_ point: NSPoint, beside: Bool = false) -> (UInt64, NSRect, Int)? {
        let probe = beside ? NSPoint(x: bounds.midX, y: point.y) : point
        guard let row = row(at: probe), row.length > 1,
              let kind = document.attribute(.rowKind, at: row.location, effectiveRange: nil) as? Int,
              kind != 2 else { return nil }
        let rect = bubble(row, kind: kind)
        guard point.y >= rect.minY, point.y <= rect.maxY, rect.contains(point) != beside else { return nil }
        let key = visibleCards.first { $0.rect.contains(point) }?.key ?? key(at: row.location)
        return (key, rect, kind)
    }

    // Never open an address through AppKit. Rust validates the active account,
    // chat and token before invoking the same actions as the other transcript.
    override func clicked(onLink link: Any, at charIndex: Int) {
        guard let id = link as? String, let token = UInt64(id), charIndex < document.length,
              document.attribute(.link, at: charIndex, effectiveRange: nil) as? String == id else { return }
        notify?(15, Int64(bitPattern: token))
    }

    func linkToken(at point: NSPoint) -> UInt64? {
        let local = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = layout.glyphIndex(for: local, in: textContainer!)
        guard glyph < layout.numberOfGlyphs,
              layout.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: textContainer!).contains(local),
              let id = document.attribute(.link, at: layout.characterIndexForGlyph(at: glyph),
                                          effectiveRange: nil) as? String else { return nil }
        return UInt64(id)
    }

    override func keyDown(with event: NSEvent) {
        if selecting && !blocked && event.keyCode == 53 { notify?(31, 0); return }
        super.keyDown(with: event)
    }

    override func rightMouseDown(with event: NSEvent) {
        guard !blocked else { return }
        if selecting { notify?(35, 0); return }
        let point = convert(event.locationInWindow, from: nil)
        if let token = linkToken(at: point) {
            notify?(16, Int64(bitPattern: token))
        } else if let (key, _, _) = hit(point) {
            notify?(9, Int64(bitPattern: key))
        } else { super.rightMouseDown(with: event) }
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard !blocked else { return }
        if selecting || event.modifierFlags.contains(.command) {
            guard event.clickCount == 1, let row = row(at: point), row.location < document.length,
                  document.attribute(.selectableMessage, at: row.location, effectiveRange: nil) != nil,
                  let hit = hit(point) ?? (selecting ? hit(point, beside: true) : nil) else { return }
            if selecting {
                press = (hit.0, event.modifierFlags.contains(.shift))
            } else {
                notify?(28, Int64(bitPattern: hit.0))
            }
            return
        }
        if !albumParents.isEmpty, let row = row(at: point) {
            var action: Int32?
            document.enumerateAttribute(.attachment, in: row) { value, part, stop in
                guard let bar = (value as? NSTextAttachment)?.attachmentCell as? HistoryAlbumControls else { return }
                action = bar.album.action(at: point, in: self.attachmentFrame(bar, at: part.location))
                stop.pointee = true
            }
            if let action {
                if event.clickCount == 1 { notify?(action, Int64(bitPattern: key(at: row.location))) }
                return
            }
        }
        if let (key, kind) = panelHit(point), kind != .call {
            if event.clickCount == 1 { notify?(kind == .quote ? 20 : 21, Int64(bitPattern: key)) }
            return
        }
        if let (key, _, _) = hit(point), let cell = visibleCards.first(where: { $0.key == key }),
           let action = cell.action(at: point) {
            if event.clickCount == 1 {
                if action == 17 || action == 24 { cell.markOrigin(in: self) }
                notify?(action, Int64(bitPattern: key))
            }
            return
        }
        if event.clickCount == 2, let (key, _, _) = hit(point, beside: true), !isCall(at: point) {
            notify?(10, Int64(bitPattern: key))
        } else { super.mouseDown(with: event) }
    }

    override func mouseDragged(with event: NSEvent) {
        guard !blocked else { return }
        guard selecting else { super.mouseDragged(with: event); return }
        guard let press else { return }
        autoscroll(with: event)
        let point = convert(event.locationInWindow, from: nil)
        guard let row = row(at: point), row.location < document.length,
              document.attribute(.selectableMessage, at: row.location, effectiveRange: nil) != nil else { return }
        let id = key(at: row.location)
        guard id != sweepTo else { return }
        sweepTo = id
        notify?(32, Int64(bitPattern: press.key))
        notify?(33, Int64(bitPattern: id))
    }

    override func mouseUp(with event: NSEvent) {
        guard !blocked else { return }
        guard selecting else { super.mouseUp(with: event); return }
        guard let press else { return }
        notify?(sweepTo == nil ? (press.shift ? 30 : 29) : 34, Int64(bitPattern: press.key))
        self.press = nil
        sweepTo = nil
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited,
            .activeInKeyWindow, .inVisibleRect], owner: self)
        addTrackingArea(area)
        tracking = area
    }

    @objc private func action(_ button: NSButton) { notify?(Int32(button.tag), Int64(bitPattern: hoverKey)) }
    func hideHover() { hover?.isHidden = true }
    func stopMotion() {
        for cell in visibleCards where cell.moving { cell.hover(false, in: self) }
    }
    override func mouseExited(with event: NSEvent) {
        hideHover()
        stopMotion()
    }

    private func isCall(at point: NSPoint) -> Bool {
        guard let row = row(at: point), row.location < document.length else { return false }
        return document.attribute(.call, at: row.location, effectiveRange: nil) != nil
    }

    override func mouseMoved(with event: NSEvent) {
        guard !selecting, !blocked else { return }
        super.mouseMoved(with: event)
        let point = convert(event.locationInWindow, from: nil)
        for cell in visibleCards { cell.hover(window?.isKeyWindow == true && cell.rect.contains(point), in: self) }
        guard #available(macOS 26, *) else { return }
        if let hover, !hover.isHidden, hover.frame.insetBy(dx: -8, dy: -8).contains(point) { return }
        guard let (key, bubble, kind) = hit(point), !isCall(at: point) else { hideHover(); return }
        if hover == nil {
            let bar = NSGlassEffectContainerView(frame: NSRect(x: 0, y: 0, width: 96, height: 28))
            bar.spacing = 0
            let holder = NSView(frame: bar.bounds)
            let actions = [("face.smiling", "Reaccionar"), ("arrowshape.turn.up.left", "Responder"),
                           ("arrowshape.turn.up.right", "Reenviar")]
            for (index, (symbol, name)) in actions.enumerated() {
                let glass = NSGlassEffectView(frame: NSRect(x: index * 34, y: 0, width: 28, height: 28))
                glass.cornerRadius = 14
                let button = historyButton(symbol, name, target: self, action: #selector(action(_:)), tag: 6 + index)
                button.contentTintColor = ink
                glass.contentView = button
                if index == 2 { forwardControl = glass }
                holder.addSubview(glass)
            }
            bar.contentView = holder
            addSubview(bar)
            hover = bar
        }
        hoverKey = key
        let forward = row(at: point).map { document.attribute(.selectableMessage, at: $0.location, effectiveRange: nil) != nil } ?? false
        forwardControl?.isHidden = !forward
        hover?.setFrameOrigin(NSPoint(x: kind == 0 ? bubble.maxX + 8 : bubble.minX - (forward ? 104 : 70), y: bubble.midY - 14))
        hover?.isHidden = false
    }
}

/// The delivery mark after a message's time, with the shapes of the chat list
/// (`strokeTicks` in chat_list.m). Text glyphs leave the two ticks apart.
final class HistoryTick: NSTextAttachmentCell {
    let tick: UInt8
    private let color: NSColor
    private let unit: CGFloat
    private let left: CGFloat
    private let size: NSSize

    private struct Key: Hashable { let tick: UInt8, font: NSFont, color: NSColor }
    private static var marks = [Key: NSTextAttachment]()

    /// Messages share one attachment per look, so equal rows stay equal.
    static func mark(_ tick: UInt8, font: NSFont, color: NSColor) -> NSTextAttachment? {
        let key = Key(tick: tick, font: font, color: color)
        if let mark = marks[key] { return mark }
        guard let cell = HistoryTick(tick, font: font, color: color) else { return nil }
        if marks.count >= 32 { marks.removeAll() } // Themes and zoom levels tried.
        let mark = NSTextAttachment(data: nil, ofType: nil)
        mark.attachmentCell = cell
        marks[key] = mark
        return mark
    }

    /// 1 pending, 2 sent, 3 delivered, 4 read, 5 failed.
    private init?(_ tick: UInt8, font: NSFont, color: NSColor) {
        guard (1...5).contains(tick) else { return nil }
        self.tick = tick
        self.color = color
        // Both shapes sit on the time's baseline and reach its capitals.
        let round = tick == 1 || tick == 5
        unit = (font.capHeight + 0.5) / (round ? 20 : 11)
        left = tick == 2 ? 4.75 : round ? 2 : 1.5
        let right: CGFloat = tick == 2 ? 19.25 : round ? 22 : 22.5
        size = NSSize(width: ceil((right - left) * unit + 2), height: ceil(font.capHeight + 2))
        super.init(textCell: "")
    }
    @available(*, unavailable) required init(coder: NSCoder) { fatalError() }

    override func cellSize() -> NSSize { size }
    override func cellBaselineOffset() -> NSPoint { NSPoint(x: 0, y: -1) }
    override func wantsToTrackMouse() -> Bool { false }

    override func draw(withFrame frame: NSRect, in view: NSView?) {
        guard let context = NSGraphicsContext.current else { return }
        let round = tick == 1 || tick == 5
        let bottom: CGFloat = round ? 22 : 17.5
        // The grid grows downwards from 1 point above the frame's foot.
        func at(_ x: CGFloat, _ y: CGFloat) -> NSPoint {
            let up = 1 + (bottom - y) * unit
            return NSPoint(x: frame.minX + 1 + (x - left) * unit,
                           y: context.isFlipped ? frame.maxY - up : frame.minY + up)
        }
        let path = NSBezierPath()
        func line(_ points: [(CGFloat, CGFloat)]) {
            path.move(to: at(points[0].0, points[0].1))
            for point in points.dropFirst() { path.line(to: at(point.0, point.1)) }
        }
        path.lineWidth = round ? 1 : 1.3
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        if round {
            let a = at(2, 2), b = at(22, 22)
            path.appendOval(in: NSRect(x: a.x, y: min(a.y, b.y), width: b.x - a.x, height: abs(b.y - a.y)))
        }
        switch tick {
        case 1: line([(12, 6), (12, 12), (16, 14)])
        case 2: line([(4.75, 13), (9.25, 17.5), (19.25, 6.5)])
        case 5: line([(12, 7), (12, 12.5)]); line([(12, 16.5), (12, 16.6)])
        default:
            line([(1.5, 13), (6, 17.5), (16, 6.5)])
            line([(11.2, 16.2), (12.5, 17.5), (22.5, 6.5)])
        }
        color.setStroke()
        path.stroke()
    }
    override func draw(withFrame frame: NSRect, in view: NSView?, characterIndex: Int, layoutManager: NSLayoutManager) {
        draw(withFrame: frame, in: view)
    }
}
