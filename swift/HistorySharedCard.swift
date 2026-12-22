import AppKit

// A single TextKit attachment keeps the card aligned in either bubble.
// Only the visible actions get NSButtons, managed by HistoryText.
final class HistorySharedCard: NSTextAttachmentCell {
    final class Action {
        let code: Int32
        let label: NSAttributedString
        let primary, pill: Bool
        var frame = NSRect.zero

        init(_ item: FSHChoice, ink: NSColor, link: NSColor, fonts: HistoryFonts = .system) {
            code = item.code
            primary = item.kind == 18
            pill = item.kind != 20
            label = NSAttributedString(string: item.label.inline, attributes: [
                .font: fonts.font(ofSize: 12.5, weight: pill ? .medium : .regular),
                .foregroundColor: pill ? (primary ? NSColor.white : ink) : link])
        }
    }

    var footer = NSAttributedString(string: "")
    let actions: [Action]
    private let map: Bool
    private let icon: NSImage?
    private let accent, dim: NSColor
    private let labels: [NSAttributedString]
    private var boxes = [NSRect]()
    private var extent = NSSize.zero

    init(_ items: UnsafeBufferPointer<FSHChoice>, ink: NSColor, dim: NSColor,
         accent: NSColor, link: NSColor, fonts: HistoryFonts = .system) {
        let head = items[0]
        self.accent = accent
        self.dim = dim
        map = head.kind == 12
        let notice = head.kind == 14 || head.kind == 15
        let symbol: String
        switch head.kind {
        case 11: symbol = "person.crop.rectangle"
        case 13: symbol = "sticker"
        case 14: symbol = "iphone"
        case 15: symbol = "exclamationmark.circle"
        default: symbol = "mappin.and.ellipse"
        }
        let config = NSImage.SymbolConfiguration(pointSize: notice ? 12 : 15, weight: .regular)
            .applying(.init(paletteColors: [notice ? dim : accent]))
        icon = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(config)
        var lines = [NSAttributedString(string: head.label.inline, attributes: [
            .font: fonts.font(ofSize: notice ? 13.5 : 14, weight: notice ? .regular : .medium),
            .foregroundColor: notice ? dim : ink])]
        if head.hint.len > 0 {
            lines.append(NSAttributedString(string: head.hint.inline, attributes: [
                .font: fonts.font(ofSize: 12.5), .foregroundColor: dim]))
        }
        for item in items where item.kind == 17 {
            lines.append(NSAttributedString(string: item.label.inline, attributes: [
                .font: fonts.font(ofSize: map ? 12.5 : 13.5), .foregroundColor: map ? dim : ink]))
        }
        labels = lines
        actions = items.filter { $0.code != 0 && $0.enabled != 0 }.map { Action($0, ink: ink, link: link, fonts: fonts) }
        super.init(textCell: "")
        setAccessibilityLabel(lines.map(\.string).joined(separator: ", "))
    }

    required init(coder: NSCoder) { fatalError() }
    override func cellSize() -> NSSize { extent }
    override func draw(withFrame frame: NSRect, in controlView: NSView?) {}

    func fit(_ width: CGFloat) {
        let limit = max(1, min(map ? 300 : 534, floor(width * 0.65) - 27))
        let indent = min(26, limit - 1)
        var right = map ? limit : 0
        var y: CGFloat = map ? 5 : 0
        boxes.removeAll(keepingCapacity: true)
        for (i, label) in labels.enumerated() {
            let x = map && i != 0 ? 0 : indent
            let bounds = label.boundingRect(with: NSSize(width: limit-x, height: .greatestFiniteMagnitude),
                                             options: [.usesLineFragmentOrigin, .usesFontLeading])
            let box = NSRect(x: x, y: y, width: min(limit-x, ceil(bounds.width)+1), height: ceil(bounds.height))
            boxes.append(box)
            right = max(right, box.maxX)
            y = box.maxY + (i == 0 ? 5 : 2)
        }
        let start = map ? 0 : indent
        var x = start
        var bottom = y
        for action in actions {
            let w = min(limit-start, ceil(action.label.size().width) + (action.pill ? 36 : 2))
            if x > start && x + w > limit { x = start; y = bottom + 4 }
            let height = max(action.pill ? 32 : 18, ceil(action.label.boundingRect(
                with: NSSize(width: max(1, w - (action.pill ? 8 : 0)), height: .greatestFiniteMagnitude),
                options: [.usesLineFragmentOrigin, .usesFontLeading]).height) + 2)
            action.frame = NSRect(x: x, y: y, width: w, height: height)
            right = max(right, action.frame.maxX)
            bottom = max(bottom, action.frame.maxY)
            x = action.frame.maxX + 8
        }
        extent = NSSize(width: min(limit, max(right, ceil(footer.size().width))),
                        height: bottom + 2 + ceil(footer.size().height))
    }

    func paint(_ frame: NSRect) {
        if let icon {
            icon.draw(in: NSRect(x: frame.minX, y: frame.minY + boxes[0].minY, width: 18, height: 18),
                      from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }
        for (label, box) in zip(labels, boxes) {
            label.draw(with: box.offsetBy(dx: frame.minX, dy: frame.minY),
                       options: [.usesLineFragmentOrigin, .usesFontLeading])
        }
        footer.draw(at: NSPoint(x: max(frame.minX, frame.maxX - ceil(footer.size().width)),
                                y: frame.maxY - ceil(footer.size().height)))
        for action in actions {
            let box = action.frame.offsetBy(dx: frame.minX, dy: frame.minY)
            if action.pill {
                let path = NSBezierPath(roundedRect: box.insetBy(dx: 0.5, dy: 0.5), xRadius: 16, yRadius: 16)
                if action.primary { accent.setFill(); path.fill() }
                else { dim.setStroke(); path.stroke() }
            }
            let size = action.label.boundingRect(with: NSSize(width: max(1, box.width - (action.pill ? 8 : 0)),
                                                              height: .greatestFiniteMagnitude),
                                                 options: [.usesLineFragmentOrigin, .usesFontLeading]).integral.size
            let rect = NSRect(x: box.midX-size.width/2, y: box.midY-size.height/2, width: size.width, height: size.height)
            action.label.draw(with: rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
        }
    }
}
