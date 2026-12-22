import AppKit

// TextKit owns one line for the strip. Create its scroll view only while that
// line is visible, and only mount cards that intersect the horizontal clip.
final class HistoryCarousel: NSTextAttachmentCell {
    struct Slide {
        let body: NSAttributedString
        let photo: HistoryMedia?
        let picture: Int32
        let pictureLabel: String
        let choices: [HistoryChoice]
        var height: CGFloat = 0
        var textFrame = NSRect.zero
        var imageFrame = NSRect.zero
    }
    let key: UInt64
    let fill: NSColor
    let previous, next: String
    private(set) var slides: [Slide]
    private(set) var step: CGFloat = 308
    private var extent = NSSize.zero
    var offset: CGFloat = 0

    init(item: FSHItem, fill: NSColor, ink: NSColor, dim: NSColor, accent: NSColor,
         link: NSColor, fonts: HistoryFonts = .system, format: (FSHSlide) -> NSAttributedString) {
        let records = UnsafeBufferPointer(start: item.slides, count: item.slide_count)
        key = item.key
        self.fill = fill
        previous = records[0].previous.string
        next = records[0].next.string
        slides = records.map { record in
            let photo = record.image.kind == 0 ? nil :
                HistoryMedia(record.image, key: item.key, ink: ink, dim: dim, accent: accent, fonts: fonts)
            let buttons = UnsafeBufferPointer(start: record.buttons, count: record.button_count).map {
                HistoryChoice($0, ink: ink, dim: dim, accent: accent, link: link, fonts: fonts)
            }
            return Slide(body: format(record), photo: photo, picture: record.picture,
                         pictureLabel: record.picture_label.string, choices: buttons)
        }
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError() }
    override func cellSize() -> NSSize { extent }
    override func draw(withFrame frame: NSRect, in controlView: NSView?) {}

    /// A card's picture while it is scrolled into the strip.
    func picture(_ index: Int, in frame: NSRect) -> NSRect? {
        guard slides.indices.contains(index), slides[index].photo != nil else { return nil }
        let image = slides[index].imageFrame
        let rect = image.offsetBy(dx: frame.minX + CGFloat(index)*step - offset, dy: frame.minY + 6)
        return rect.midX > frame.minX && rect.midX < frame.maxX ? rect : nil
    }

    func fit(_ available: CGFloat) {
        let viewport = max(1, min(650, available - 62, CGFloat(slides.count) * 308 - 8))
        let width = max(1, min(280, viewport - (slides.count > 1 ? 36 : 20)))
        step = width + 28
        var tallest: CGFloat = 0
        for index in slides.indices {
            var slide = slides[index]
            var y: CGFloat = 6
            if slide.photo != nil {
                slide.imageFrame = NSRect(x: 10, y: y, width: width, height: ceil(width * 0.56))
                y = slide.imageFrame.maxY + 6
            }
            if slide.body.length > 0 {
                let box = slide.body.boundingRect(with: NSSize(width: width, height: .greatestFiniteMagnitude),
                                                  options: [.usesLineFragmentOrigin, .usesFontLeading])
                slide.textFrame = NSRect(x: 10, y: y, width: width, height: ceil(box.height) + 2)
                y = slide.textFrame.maxY + 2
            }
            for choice in slide.choices {
                choice.fitContent(width)
                y += choice.cellSize().height
            }
            slide.height = y + 5
            tallest = max(tallest, slide.height)
            slides[index] = slide
        }
        extent = NSSize(width: viewport, height: tallest + 6)
    }
}

private final class StripDocument: NSView {
    override var isFlipped: Bool { true }
}

private final class StripScroll: NSScrollView {
    weak var history: HistoryText?
    override func scrollWheel(with event: NSEvent) {
        let dx = event.scrollingDeltaX
        let dy = event.scrollingDeltaY
        let shift = event.modifierFlags.contains(.shift)
        guard shift || abs(dx) > abs(dy) else {
            history?.enclosingScrollView?.scrollWheel(with: event)
            return
        }
        // No horizontal scroller is drawn. Apply pixel deltas (including
        // trackpad momentum) to this clip only, even at either edge.
        let delta = shift && dx == 0 ? dy : dx
        let distance = delta * (event.hasPreciseScrollingDeltas ? 1 : horizontalLineScroll)
        let limit = max(0, (documentView?.bounds.width ?? 0) - contentView.bounds.width)
        let x = min(limit, max(0, contentView.bounds.minX - distance))
        contentView.scroll(to: NSPoint(x: x, y: 0))
        reflectScrolledClipView(contentView)
    }
}

final class HistoryStrip: NSView {
    let cell: HistoryCarousel
    private let scroll = StripScroll()
    private let document = StripDocument()
    private var mounted = [Int: SlideView]()
    private var arrows = [NSView]()
    private weak var history: HistoryText?
    override var isFlipped: Bool { true }

    init(_ cell: HistoryCarousel, history: HistoryText) {
        self.cell = cell
        self.history = history
        super.init(frame: .zero)
        scroll.history = history
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.automaticallyAdjustsContentInsets = false
        scroll.horizontalScrollElasticity = .none
        scroll.verticalScrollElasticity = .none
        scroll.documentView = document
        scroll.contentView.postsBoundsChangedNotifications = true
        addSubview(scroll)
        for direction in [-1, 1] {
            let button = historyButton(direction < 0 ? "chevron.left" : "chevron.right",
                                       direction < 0 ? cell.previous : cell.next,
                                       target: self, action: #selector(moveCard(_:)), tag: direction)
            button.frame = NSRect(x: 0, y: 0, width: 40, height: 40)
            let plate: NSView
            if #available(macOS 26, *) {
                let glass = NSGlassEffectView(frame: button.frame)
                glass.cornerRadius = 20
                glass.contentView = button
                plate = glass
            } else {
                button.isBordered = true
                button.bezelStyle = .circular
                plate = button
            }
            addSubview(plate)
            arrows.append(plate)
        }
        NotificationCenter.default.addObserver(self, selector: #selector(refresh),
            name: NSView.boundsDidChangeNotification, object: scroll.contentView)
    }
    required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let history, !history.selecting, !history.blocked else { return nil }
        return super.hitTest(point)
    }

    func place(_ rect: NSRect) {
        let saved = cell.offset
        frame = rect
        scroll.frame = bounds
        document.frame.size = NSSize(width: CGFloat(cell.slides.count) * cell.step - 8, height: bounds.height)
        arrows[0].frame.origin = NSPoint(x: 6, y: bounds.midY - 20)
        arrows[1].frame.origin = NSPoint(x: bounds.width - 46, y: bounds.midY - 20)
        jump(saved)
    }

    @objc private func moveCard(_ sender: NSButton) {
        guard let history, !history.selecting, !history.blocked else { return }
        jump(cell.offset + CGFloat(sender.tag) * cell.step)
    }

    private var limit: CGFloat { max(0, document.bounds.width - scroll.contentView.bounds.width) }

    private func jump(_ position: CGFloat) {
        scroll.contentView.scroll(to: NSPoint(x: min(limit, max(0, position)), y: 0))
        scroll.reflectScrolledClipView(scroll.contentView)
        refresh()
    }

    @objc private func refresh() {
        guard let history, bounds.width > 0 else { return }
        let viewport = scroll.contentView.bounds
        cell.offset = viewport.minX
        arrows[0].isHidden = cell.offset <= 1
        arrows[1].isHidden = cell.offset >= limit - 1
        let first = max(0, Int(floor(viewport.minX / cell.step)))
        let last = min(cell.slides.count, Int(ceil(viewport.maxX / cell.step)))
        var stale = Set(mounted.keys)
        if first < last {
            for index in first..<last {
                let slide = cell.slides[index]
                let box = NSRect(x: CGFloat(index) * cell.step, y: 6, width: cell.step - 8, height: slide.height)
                guard box.intersects(viewport) else { continue }
                stale.remove(index)
                if mounted[index]?.frame == box { continue }
                mounted.removeValue(forKey: index)?.retire()
                let view = SlideView(slide, frame: box, parent: cell, history: history)
                mounted[index] = view
                document.addSubview(view)
            }
        }
        for index in stale { mounted.removeValue(forKey: index)?.retire() }
    }

    func retire() {
        NotificationCenter.default.removeObserver(self)
        for view in mounted.values { view.retire() }
        mounted.removeAll()
        removeFromSuperview()
    }
}

private final class SlideText: NSTextView {
    weak var history: HistoryText?
    override func clicked(onLink link: Any, at index: Int) {
        guard let id = link as? String, let token = UInt64(id), let storage = textStorage,
              index < storage.length, storage.attribute(.link, at: index, effectiveRange: nil) as? String == id else { return }
        guard let history, !history.selecting, !history.blocked else { return }
        history.notify?(15, Int64(bitPattern: token))
    }

    override func rightMouseDown(with event: NSEvent) {
        guard let history, !history.selecting, !history.blocked else { return }
        let index = characterIndexForInsertion(at: convert(event.locationInWindow, from: nil))
        if let storage = textStorage, index < storage.length,
           let id = storage.attribute(.link, at: index, effectiveRange: nil) as? String, let token = UInt64(id) {
            history.notify?(16, Int64(bitPattern: token))
        } else {
            history.rightMouseDown(with: event)
        }
    }

    override func scrollWheel(with event: NSEvent) { superview?.scrollWheel(with: event) }
}

private final class SlideView: NSView {
    let slide: HistoryCarousel.Slide
    let parent: HistoryCarousel
    weak var history: HistoryText?
    override var isFlipped: Bool { true }

    init(_ slide: HistoryCarousel.Slide, frame: NSRect, parent: HistoryCarousel, history: HistoryText) {
        self.slide = slide
        self.parent = parent
        self.history = history
        super.init(frame: frame)
        if let photo = slide.photo {
            control(slide.imageFrame, code: slide.picture, enabled: photo.downloadState != 2,
                    label: slide.pictureLabel, hint: slide.pictureLabel)
        }
        if slide.body.length > 0 {
            let text = SlideText(frame: slide.textFrame)
            text.history = history
            text.drawsBackground = false
            text.isEditable = false
            text.isSelectable = true
            text.isVerticallyResizable = false
            text.textContainerInset = .zero
            text.textContainer?.lineFragmentPadding = 0
            text.linkTextAttributes = [.cursor: NSCursor.pointingHand]
            text.textStorage?.setAttributedString(slide.body)
            addSubview(text)
        }
        eachChoice { choice, rect in
            control(rect.insetBy(dx: -10, dy: 0), code: choice.code, enabled: choice.available,
                    label: choice.label.string, hint: choice.hint)
        }
    }
    required init?(coder: NSCoder) { fatalError() }

    func retire() {
        slide.photo?.releasePreview()
        removeFromSuperview()
    }

    private func control(_ rect: NSRect, code: Int32, enabled: Bool, label: String, hint: String) {
        let button = HistoryChoiceButton(frame: rect)
        button.target = self
        button.action = #selector(activate(_:))
        button.tag = Int(code)
        button.isBordered = false
        button.isEnabled = enabled
        button.setAccessibilityLabel(label)
        button.toolTip = hint.isEmpty ? nil : hint
        button.setAccessibilityHelp(button.toolTip)
        addSubview(button)
    }

    @objc private func activate(_ sender: NSButton) {
        guard let history, !history.blocked, !history.selecting, sender.isEnabled, window != nil else { return }
        if sender.tag == Int(slide.picture) { slide.photo?.markOrigin(in: self) }
        history.notify?(Int32(sender.tag), Int64(bitPattern: parent.key))
    }

    private func eachChoice(_ visit: (HistoryChoice, NSRect) -> Void) {
        var y = bounds.height - 5
        for choice in slide.choices.reversed() {
            let size = choice.cellSize()
            y -= size.height
            visit(choice, NSRect(origin: NSPoint(x: 10, y: y), size: size))
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        parent.fill.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 10, yRadius: 10).fill()
        if let history, let photo = slide.photo, slide.imageFrame.intersects(dirtyRect) {
            photo.paint(slide.imageFrame, in: history, slide: self, download: slide.picture - 1)
        }
        eachChoice { choice, rect in choice.paint(rect) }
    }
}
