import AppKit

// TextKit lays out every choice. Only buttons intersecting the viewport have
// a view, and the action is an index, never a protocol identifier or key.
final class HistoryChoice: NSTextAttachmentCell {
    let kind: UInt8
    let code: Int32
    let available: Bool
    let selected: Bool
    let hint: String
    let label: NSAttributedString
    let tally: NSAttributedString
    private let symbol: NSImage?
    private let color: NSColor
    private let fraction: CGFloat
    private var extent = NSSize.zero
    private var textSize = NSSize.zero
    var requested = false

    init(_ item: FSHChoice, ink: NSColor, dim: NSColor, accent: NSColor, link: NSColor, fonts: HistoryFonts = .system) {
        kind = item.kind
        code = item.code
        available = item.enabled != 0
        selected = item.selected != 0
        hint = item.hint.string
        fraction = item.voters > 0 ? min(1, CGFloat(item.count) / CGFloat(item.voters)) : 0
        let option = kind == 2
        let action = (4...9).contains(kind)
        color = option ? (selected ? accent : dim) : (action && available ? (kind == 4 ? link : accent) : dim)
        let size: CGFloat = option ? 13.5 : (kind == 3 ? 11 : (kind == 1 ? 11.5 : 12))
        label = NSAttributedString(string: item.label.inline, attributes: [
            .font: fonts.font(ofSize: size, weight: .regular),
            .foregroundColor: option ? ink : color])
        tally = NSAttributedString(string: option ? String(item.count) : "", attributes: [
            .font: fonts.font(ofSize: 12), .foregroundColor: dim])
        let name: String?
        switch kind {
        case 2: name = selected ? "checkmark.circle.fill" : "circle"
        case 5: name = "arrow.up.right.square"
        case 6: name = "arrowshape.turn.up.left"
        case 7: name = "doc.on.doc"
        case 8: name = "list.bullet"
        case 9: name = "iphone"
        default: name = nil
        }
        let config = NSImage.SymbolConfiguration(pointSize: option ? 17 : 12, weight: .regular)
            .applying(.init(paletteColors: option && selected ? [.white, color] : [color]))
        symbol = name.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil)?.withSymbolConfiguration(config) }
        super.init(textCell: "")
        setAccessibilityLabel(label.string)
    }

    required init(coder: NSCoder) { fatalError() }
    override func cellSize() -> NSSize { extent }

    func fit(_ available: CGFloat) {
        fitContent(max(1, min(319, floor(available * 0.65) - 27)))
    }

    func fitContent(_ width: CGFloat) {
        let reserve: CGFloat = kind == 2 ? 36 + ceil(tally.size().width) : (symbol == nil ? 0 : 22)
        let rect = label.boundingRect(with: NSSize(width: max(1, width - reserve), height: .greatestFiniteMagnitude),
                                      options: [.usesLineFragmentOrigin, .usesFontLeading])
        textSize = NSSize(width: min(width, ceil(rect.width) + 1), height: ceil(rect.height))
        let height: CGFloat
        switch kind {
        case 2: height = max(56, textSize.height + 32)
        case 4...9: height = max(44, textSize.height + 14)
        default: height = textSize.height + 3
        }
        extent = NSSize(width: width, height: height)
    }

    func paint(_ frame: NSRect) {
        let option = kind == 2
        let action = (4...9).contains(kind)
        let mid = frame.midY - (option ? 6 : 0)
        let gap: CGFloat = option ? 27 : (symbol == nil ? 0 : 22)
        let x = action ? max(frame.minX, frame.midX - (textSize.width + gap) / 2) : frame.minX
        if action {
            NSColor.separatorColor.setFill()
            NSRect(x: frame.minX - 10, y: frame.minY, width: frame.width + 20, height: 0.5).fill()
        }
        if let symbol {
            symbol.draw(in: NSRect(x: x + (18 - symbol.size.width)/2, y: mid - symbol.size.height/2,
                                   width: symbol.size.width, height: symbol.size.height),
                        from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }
        label.draw(with: NSRect(x: x + gap, y: mid - textSize.height/2, width: textSize.width, height: textSize.height),
                   options: [.usesLineFragmentOrigin, .usesFontLeading])
        if option {
            tally.draw(at: NSPoint(x: frame.maxX - ceil(tally.size().width), y: mid - tally.size().height/2))
            var bar = NSRect(x: frame.minX + gap, y: frame.maxY - 10, width: max(1, frame.width - gap), height: 6)
            NSColor.labelColor.withAlphaComponent(0.09).setFill()
            NSBezierPath(roundedRect: bar, xRadius: 3, yRadius: 3).fill()
            if fraction > 0 {
                color.setFill()
                bar.size.width *= fraction
                NSBezierPath(roundedRect: bar, xRadius: 3, yRadius: 3).fill()
            }
        }
    }
}

final class HistoryChoiceButton: NSButton {
    var key: UInt64 = 0
    override func draw(_ dirtyRect: NSRect) {
        if isHighlighted {
            NSColor.labelColor.withAlphaComponent(0.06).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
        }
    }
}
